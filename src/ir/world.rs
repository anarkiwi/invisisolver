//! Timers, map, actors, object flags and vocabulary read from story code and data.
use super::{
    Program,
    calls::{Resolver, Site, Values, Via, effect, returns},
    condition::Conditions,
    ssa::{Function, Op, Value as Atom, Value::Global, Value::Input, Value::Ref, Value::Word},
};
use crate::{Vm, grammar::properties, syntax::Tables};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Globals holding the action and its objects while a command runs.
#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Roles {
    pub action: BTreeSet<u8>,
    pub direct: BTreeSet<u8>,
    pub indirect: BTreeSet<u8>,
    pub actor: BTreeSet<u8>,
}

/// The table entry a pointer designates, in terms of its scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Routine(Atom),
    Pointer(u8),
}

/// A write to a timer entry.
#[derive(Clone, Debug, Serialize)]
pub(super) struct Operation {
    pub routine: usize,
    pub pc: usize,
    /// The table store reached from this site.
    pub store: usize,
    pub column: u16,
    pub value: Values,
}

pub(super) struct Timers {
    pub clock: Site,
    pub column: u16,
    pub operations: BTreeMap<usize, Vec<Operation>>,
}

/// Equality of atoms, ignoring where a global was read.
fn same(a: Atom, b: Atom) -> bool {
    match (a, b) {
        (Global { slot: a, .. }, Global { slot: b, .. }) => a == b,
        _ => a == b,
    }
}

/// Values joined into an atom through phis.
fn joined(f: &Function, atom: Atom) -> BTreeSet<Atom> {
    let mut seen = BTreeSet::new();
    let mut pending = vec![atom];
    while let Some(v) = pending.pop() {
        if seen.insert(v)
            && let Ref(id) = v
        {
            match f.defs[&id].op {
                Op::Phi(_) => pending.extend(&f.defs[&id].args),
                Op::Choose => pending.extend(&f.defs[&id].args[2..]),
                _ => {}
            }
        }
    }
    seen
}

fn slots(f: &Function, atom: Atom) -> impl Iterator<Item = u8> {
    joined(f, atom).into_iter().filter_map(|v| match v {
        Global { slot, .. } => Some(slot),
        _ => None,
    })
}

impl Roles {
    /// Read the roles from the routine that indexes the action table.
    pub fn new(functions: &Program, r: &Resolver) -> Self {
        let layout = r.layout;
        let mut roles = Self::default();
        let actions = |word: &u16| layout.actions() == Some(usize::from(*word));
        let mut performs = BTreeSet::new();
        for (&base, f) in functions {
            for d in f.defs.values().filter(|d| d.op == Op::WordAt) {
                if r.exact(base, d.args[0]).iter().flatten().any(actions) {
                    performs.insert(base);
                }
            }
        }
        for base in performs {
            let f = &functions[&base];
            for e in &f.effects {
                if let Op::StoreGlobal(slot) = e.op {
                    let from = joined(f, e.args[0]);
                    for (i, role) in [&mut roles.action, &mut roles.direct, &mut roles.indirect]
                        .into_iter()
                        .enumerate()
                    {
                        if from.contains(&Input(i as u8)) {
                            role.insert(slot);
                        }
                    }
                }
            }
            for e in f.effects.iter().filter(|e| e.op == Op::Call) {
                for slot in e.args.iter().filter_map(|&v| match v {
                    Ref(id) if f.defs[&id].op == Op::Property => match f.defs[&id].args[0] {
                        Global {
                            slot: slot @ 1.., ..
                        } => Some(slot),
                        _ => None,
                    },
                    _ => None,
                }) {
                    if !roles.direct.contains(&slot) && !roles.indirect.contains(&slot) {
                        roles.actor.insert(slot);
                    }
                }
            }
        }
        roles
    }
}

impl Timers {
    /// The clock calls a routine column of a table it walks with an offset.
    pub fn new(functions: &Program, r: &Resolver) -> Vec<Self> {
        let mut clocks = BTreeMap::new();
        for (&(base, pc), values) in &r.calls.sites {
            let f = &functions[&base];
            let queued = |v: &Via| matches!(v, Via::Queued { .. });
            if let Ref(id) = effect(f, pc).args[0]
                && f.defs[&id].op == Op::WordAt
                && let Word(column) = f.defs[&id].args[1]
                && values.words.values().flatten().any(queued)
                && f.effects.iter().any(|e| {
                    e.op == Op::StoreWord
                        && same(e.args[0], f.defs[&id].args[0])
                        && e.args[1] != Word(column)
                })
            {
                clocks.entry(base).or_insert((pc, column, id));
            }
        }
        clocks
            .into_iter()
            .map(|(base, (pc, column, id))| {
                let table = functions[&base].defs[&id].args[0];
                let mut timers = Self {
                    clock: (base, pc),
                    column,
                    operations: BTreeMap::new(),
                };
                timers.collect(functions, r, base, table);
                timers
            })
            .collect()
    }

    /// The input naming the routine sought or registered by an accessor.
    fn accessor(&self, f: &Function) -> Option<Atom> {
        let column = |v: &Atom| matches!(v, Ref(id) if f.defs[id].op == Op::WordAt && f.defs[id].args[1] == Word(self.column));
        f.effects
            .iter()
            .filter(|e| e.op == Op::StoreWord && e.args[1] == Word(self.column))
            .map(|e| e.args[2])
            .chain(
                f.defs
                    .values()
                    .filter(|d| d.op == Op::EqAny)
                    .filter_map(|d| match d.args[..] {
                        [a, b] if column(&a) => Some(b),
                        [a, b] if column(&b) => Some(a),
                        _ => None,
                    }),
            )
            .find(|v| matches!(v, Input(_)))
    }

    /// Entries a pointer can designate.
    fn keys(
        &self,
        functions: &Program,
        base: usize,
        pointer: Atom,
        seen: &mut BTreeSet<(usize, Atom)>,
    ) -> BTreeSet<Key> {
        let f = &functions[&base];
        let mut keys = BTreeSet::new();
        if !seen.insert((base, pointer)) {
            return keys;
        }
        for v in joined(f, pointer) {
            match v {
                Input(i) => {
                    keys.insert(Key::Pointer(i));
                }
                Atom::Result(pc) => {
                    let call = effect(f, pc);
                    let Some(&Word(packed)) = call.args.first().filter(|_| call.op == Op::Call)
                    else {
                        continue;
                    };
                    let target = 2 * usize::from(packed);
                    let Some(g) = functions.get(&target) else {
                        continue;
                    };
                    let bind = |v| super::bind(v, &call.args[1..], &g.defaults);
                    let found: Vec<_> = returns(g)
                        .flat_map(|v| self.keys(functions, target, v, seen))
                        .collect();
                    for key in found {
                        match key {
                            Key::Routine(v) => {
                                keys.insert(Key::Routine(bind(v)));
                            }
                            Key::Pointer(i) => {
                                keys.extend(self.keys(functions, base, bind(Input(i)), seen));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let walks = joined(f, pointer)
            .iter()
            .any(|v| matches!(v, Ref(id) if matches!(f.defs[id].op, Op::Add | Op::WordAt)));
        if walks && let Some(name) = self.accessor(f) {
            keys.insert(Key::Routine(name));
        }
        keys
    }

    fn collect(&mut self, functions: &Program, r: &Resolver, clock: usize, table: Atom) {
        let mut found = BTreeMap::new();
        let mut pending = Vec::new();
        for (&base, f) in functions.iter().filter(|(b, _)| **b != clock) {
            for e in f.effects.iter().filter(|e| e.op == Op::StoreWord) {
                if let Word(column) = e.args[1]
                    && r.overlap((clock, table), (base, e.args[0]))
                {
                    let joins = |v: &Atom| matches!(v, Ref(id) if matches!(f.defs[id].op, Op::Phi(_) | Op::Choose));
                    for key in self.keys(functions, base, e.args[0], &mut BTreeSet::new()) {
                        for v in joined(f, e.args[2]).into_iter().filter(|v| !joins(v)) {
                            pending.push((base, e.pc, key, column, (base, v), e.pc));
                        }
                    }
                }
            }
        }
        let mut seen = BTreeSet::new();
        while let Some(row) = pending.pop() {
            if !seen.insert(row) {
                continue;
            }
            let (base, pc, key, column, value, store) = row;
            if let Key::Routine(name) = key
                && !matches!(name, Input(_))
            {
                for &packed in r.values(base, name).words.keys() {
                    if let Some(target) = r.layout.routine(packed) {
                        let value = r.values(value.0, value.1);
                        let merged = found
                            .entry((target, pc, store, column, base))
                            .or_insert_with(Values::default);
                        merged.open |= value.open;
                        for (&word, via) in &value.words {
                            merged.words.entry(word).or_default().extend(via);
                        }
                    }
                }
                continue;
            }
            for &(caller, at) in r.callers.get(&base).into_iter().flatten() {
                let args = &effect(&functions[&caller], at).args[1..];
                let bind = |v| super::bind(v, args, &functions[&base].defaults);
                let value = match value {
                    (scope, v @ Input(_)) if scope == base => (caller, bind(v)),
                    other => other,
                };
                let keys = match key {
                    Key::Routine(v) => BTreeSet::from([Key::Routine(bind(v))]),
                    Key::Pointer(i) => {
                        self.keys(functions, caller, bind(Input(i)), &mut BTreeSet::new())
                    }
                };
                pending.extend(
                    keys.into_iter()
                        .map(|key| (caller, at, key, column, value, store)),
                );
            }
        }
        for ((target, pc, store, column, routine), value) in found {
            let row = Operation {
                routine,
                pc,
                store,
                column,
                value,
            };
            self.operations.entry(target).or_default().push(row);
        }
    }
}

/// How a direction property leads out of a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Passage {
    Open { to: u8 },
    Blocked { text: usize },
    Routine { routine: usize },
    Flag { to: u8, global: u8 },
    Door { to: u8, door: u8 },
}

impl Passage {
    pub fn decode(data: &[u8]) -> Option<Self> {
        Some(match *data {
            [to] => Self::Open { to },
            [a, b] => Self::Blocked {
                text: 2 * usize::from(u16::from_be_bytes([a, b])),
            },
            [a, b, 0] => Self::Routine {
                routine: 2 * usize::from(u16::from_be_bytes([a, b])),
            },
            [to, variable @ 16..=255, _, _] => Self::Flag {
                to,
                global: variable - 16,
            },
            [to, door, _, _, _] => Self::Door { to, door },
            _ => return None,
        })
    }
}

pub(super) struct World<'a> {
    pub functions: &'a Program,
    pub resolver: &'a Resolver<'a>,
    pub tables: Option<&'a Tables<'a>>,
    pub roles: &'a Roles,
}

/// Word classes in the low bits and flags of a V3 dictionary entry.
fn adjectives<'a>(story: &[u8], entries: &'a HashMap<String, usize>) -> BTreeMap<u8, Vec<&'a str>> {
    let mut ids = BTreeMap::<_, Vec<_>>::new();
    for (name, &at) in entries {
        let flags = story[at + 4];
        if flags & 32 != 0 {
            let id = story[at + 5 + usize::from(flags & 3 != 2)];
            ids.entry(id).or_default().push(name.as_str());
        }
    }
    ids.values_mut().for_each(|names| names.sort_unstable());
    ids
}

impl World<'_> {
    pub fn exits(&self) -> impl Iterator<Item = (u8, u8, Passage)> + '_ {
        let directions = self.tables.map(|t| &t.directions);
        self.resolver
            .layout
            .properties
            .iter()
            .filter(move |p| directions.is_some_and(|d| d.contains_key(&p.number)))
            .filter_map(|p| Some((p.object, p.number, Passage::decode(&p.data)?)))
    }

    /// Values an exit routine can return as rooms, and whether others are possible.
    fn returns(&self, routine: usize) -> (BTreeSet<u16>, bool) {
        let mut to = BTreeSet::new();
        let mut open = false;
        for v in self.functions.get(&routine).into_iter().flat_map(returns) {
            let values = self.resolver.values(routine, v);
            to.extend(values.words.keys().copied().filter(|&w| w > 1));
            open |= values.open;
        }
        (to, open)
    }

    pub fn returned(&self, routine: usize) -> Vec<u8> {
        let rooms = self.returns(routine).0.into_iter();
        rooms.filter_map(|w| u8::try_from(w).ok()).collect()
    }

    fn timers(&self, conditions: &mut Conditions, formulas: &mut Vec<usize>) -> Value {
        Timers::new(self.functions, self.resolver)
            .into_iter()
            .map(|t| {
                let condition = conditions.local(t.clock.0, t.clock.1);
                formulas.push(condition);
                let values = &self.resolver.calls.sites[&t.clock];
                let routines: BTreeMap<_, _> = values
                    .words
                    .keys()
                    .map(|&w| {
                        let routine = 2 * usize::from(w);
                        (routine, t.operations.get(&routine))
                    })
                    .collect();
                json!({"routine":t.clock.0,"pc":t.clock.1,"column":t.column,
                    "condition":condition,"callbacks":routines})
            })
            .collect()
    }

    fn map(&self) -> Value {
        let directions = self.tables.map(|t| &t.directions);
        let mut rooms = BTreeMap::<u8, Vec<Value>>::new();
        for (room, number, passage) in self.exits() {
            let mut row = json!(passage);
            row["directions"] = json!(directions.unwrap()[&number]);
            if let Passage::Routine { routine } = passage
                && self.functions.contains_key(&routine)
            {
                let (to, open) = self.returns(routine);
                row["returns"] = json!({"rooms":to,"open":open});
            }
            rooms.entry(room).or_default().push(row);
        }
        let mut moves = Vec::new();
        for (&base, f) in self.functions {
            for e in f.effects.iter().filter(|e| e.op == Op::StoreGlobal(0)) {
                let values = self.resolver.values(base, e.args[0]);
                moves.push(json!({"routine":base,"pc":e.pc,"to":*values}));
            }
        }
        json!({"rooms":rooms,"moves":moves})
    }

    /// Who can act, and the condition for each change of actor.
    fn actors(&self, conditions: &mut Conditions, formulas: &mut Vec<usize>) -> Value {
        let mut slots = BTreeMap::new();
        for &slot in &self.roles.actor {
            let mut sources = Vec::new();
            for (&base, f) in self.functions {
                for e in &f.effects {
                    if e.op != Op::StoreGlobal(slot) {
                        continue;
                    }
                    let condition = conditions.local(base, e.pc);
                    formulas.push(condition);
                    let values = self.resolver.values(base, e.args[0]);
                    let flags: BTreeSet<_> = super::attributes(f, e.pc)
                        .filter_map(|(object, bit, set)| match bit {
                            Word(bit) if set && same(object, e.args[0]) => Some(bit),
                            _ => None,
                        })
                        .collect();
                    sources.push(json!({"routine":base,"pc":e.pc,"value":e.args[0],
                        "objects":values.words.keys().collect::<Vec<_>>(),"open":values.open,
                        "flags":flags,"condition":condition}));
                }
            }
            let initial = self.resolver.layout.global(slot);
            slots.insert(slot, json!({"initial":initial,"sources":sources}));
        }
        json!(slots)
    }

    /// Flags and numeric properties each action reads or writes on its objects.
    fn flags(&self) -> Value {
        let Some(t) = self.tables else {
            return Value::Null;
        };
        let mut rows = BTreeMap::<String, BTreeMap<&str, BTreeSet<usize>>>::new();
        for (action, routines) in t.actions.iter().zip(&t.before).enumerate() {
            for f in [routines.0, routines.1]
                .into_iter()
                .filter_map(|r| self.functions.get(r))
            {
                let owner = |v: Atom| {
                    slots(f, v).find_map(|slot| {
                        if self.roles.direct.contains(&slot) {
                            Some("direct")
                        } else {
                            self.roles.indirect.contains(&slot).then_some("indirect")
                        }
                    })
                };
                let mut record = |kind, object, number, verb| {
                    if let (Some(owner), Word(number)) = (owner(object), number) {
                        rows.entry(format!("{kind}:{number}:{owner}"))
                            .or_default()
                            .entry(verb)
                            .or_default()
                            .insert(action);
                    }
                };
                for e in f.effects.iter().chain(f.defs.values()) {
                    let verb = match e.op {
                        Op::SetAttribute => "set",
                        Op::ClearAttribute => "cleared",
                        Op::Attribute => "tested",
                        Op::Property => {
                            record("property", e.args[0], e.args[1], "read");
                            continue;
                        }
                        Op::StoreProperty => {
                            record("property", e.args[0], e.args[1], "written");
                            continue;
                        }
                        _ => continue,
                    };
                    record("attribute", e.args[0], e.args[1], verb);
                }
            }
        }
        json!(rows)
    }

    /// Words naming objects and words the code compares by address.
    fn vocabulary(&self, vm: &Vm, story: &[u8]) -> Value {
        let entries = vm.entries();
        let ids = adjectives(story, entries);
        let layout = self.resolver.layout;
        // Adjective numbers are byte lists that the parser reads by address.
        let mut read = BTreeSet::new();
        for (&base, f) in self.functions {
            for d in f.defs.values().filter(|d| d.op == Op::PropertyAddress) {
                read.extend(self.resolver.exact(base, d.args[1]).into_iter().flatten());
            }
        }
        let directions = self.tables.map(|t| &t.directions);
        let mut coverage = BTreeMap::<u8, isize>::new();
        for p in &layout.properties {
            if directions.is_some_and(|d| d.contains_key(&p.number))
                || !read.contains(&p.number.into())
            {
                continue;
            }
            *coverage.entry(p.number).or_default() += p
                .data
                .iter()
                .map(|id| if ids.contains_key(id) { 1 } else { -1 })
                .sum::<isize>();
        }
        let adjective = coverage
            .into_iter()
            .max_by_key(|&(_, net)| net)
            .map(|(n, _)| n);
        let grammar = crate::grammar::Grammar::parse(story, entries).ok();
        let objects: BTreeMap<_, _> = (1..=layout.objects as u8)
            .filter_map(|id| {
                let nouns = grammar.as_ref()?.nouns.get(usize::from(id))?;
                let adjectives: Vec<_> = properties(story, crate::entry(story, id))
                    .filter(|&(n, _)| Some(n) == adjective)
                    .flat_map(|(_, data)| data)
                    .filter_map(|id| ids.get(id))
                    .collect();
                let row = json!({"name":vm.get_object_name(id.into()),"nouns":nouns,"adjectives":adjectives});
                Some((id, row))
            })
            .collect();
        let words: BTreeMap<_, _> = entries.iter().map(|(name, &at)| (at, name)).collect();
        let mut special = BTreeMap::<&String, BTreeSet<usize>>::new();
        for f in self.functions.values() {
            for d in f.defs.values().filter(|d| d.op == Op::EqAny) {
                for v in &d.args {
                    if let Word(at) = v
                        && let Some(name) = words.get(&usize::from(*at))
                    {
                        special.entry(name).or_default().insert(d.pc);
                    }
                }
            }
        }
        json!({"objects":objects,"compared":special})
    }

    pub fn report(&self, vm: &Vm, story: &[u8]) -> Value {
        let mut conditions = Conditions::new(self.functions);
        let mut formulas = Vec::new();
        let timers = self.timers(&mut conditions, &mut formulas);
        let actors = self.actors(&mut conditions, &mut formulas);
        json!({"roles":self.roles,"timers":timers,"map":self.map(),"actors":actors,
            "flags":self.flags(),"vocabulary":self.vocabulary(vm, story),
            "nodes":conditions.export(formulas)})
    }
}

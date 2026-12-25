//! Alternatives and requirements for reaching a field value.
use super::{
    calls::{Resolver, Site, Via, effect},
    condition::{Conditions, Node},
    control,
    ssa::{Edge, Op, Value as Atom, Value::Global, Value::Input, Value::Ref, Value::Word},
    world::{Passage, Roles},
};
use crate::{Vm, syntax::Tables};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Words satisfying a goal, or its complement.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub(super) struct Want {
    pub words: BTreeSet<u16>,
    pub member: bool,
}

impl Want {
    fn is(word: u16) -> Self {
        Self {
            words: BTreeSet::from([word]),
            member: true,
        }
    }

    fn accepts(&self, word: u16) -> bool {
        self.words.contains(&word) == self.member
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Field {
    Global(u8),
    Attribute(u8, u8),
    Property(u8, u8),
    Parent(u8),
}

impl std::fmt::Display for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Global(n) => write!(f, "global:{n}"),
            Self::Attribute(o, n) => write!(f, "attribute:{o}:{n}"),
            Self::Property(o, n) => write!(f, "property:{o}:{n}"),
            Self::Parent(o) => write!(f, "parent:{o}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Goal {
    pub field: Field,
    pub want: Want,
}

impl Goal {
    /// Parse `room=NAME`, `FIELD=VALUE` or `FIELD!=VALUE`.
    pub fn parse(text: &str, vm: &Vm, objects: usize) -> Result<Self> {
        let (key, value) = text.split_once('=').context("expected FIELD=VALUE")?;
        let (key, member) = key.strip_suffix('!').map_or((key, true), |k| (k, false));
        let object = |name: &str| -> Result<u16> {
            if let Ok(id) = name.parse::<u16>() {
                ensure!(usize::from(id) <= objects, "object {id} is out of range");
                return Ok(id);
            }
            let found: Vec<_> = (1..=objects as u16)
                .filter(|&id| vm.get_object_name(id).eq_ignore_ascii_case(name))
                .collect();
            match found[..] {
                [id] => Ok(id),
                [] => bail!("no object named {name}"),
                _ => bail!("{name} names objects {found:?}"),
            }
        };
        let id = |name: &str| -> Result<u8> {
            let id = u8::try_from(object(name)?)?;
            ensure!(id != 0, "object zero has no fields");
            Ok(id)
        };
        let parts: Vec<_> = key.split(':').collect();
        let number = |text: &str, limit: u8| -> Result<u8> {
            let n = text.parse()?;
            ensure!(n < limit, "{n} is out of range");
            Ok(n)
        };
        let (field, value) = match parts[..] {
            ["room"] => (Field::Global(0), object(value)?),
            ["global", n] => (Field::Global(number(n, 240)?), value.parse()?),
            ["parent", o] => (Field::Parent(id(o)?), object(value)?),
            ["attribute", o, n] => (Field::Attribute(id(o)?, number(n, 32)?), value.parse()?),
            ["property", o, n] => (Field::Property(id(o)?, number(n, 32)?), value.parse()?),
            _ => bail!("unknown field {key}"),
        };
        let words = BTreeSet::from([value]);
        Ok(Self {
            field,
            want: Want { words, member },
        })
    }

    fn key(&self) -> String {
        let sign = if self.want.member { "=" } else { "!=" };
        let words: Vec<_> = self.want.words.iter().map(u16::to_string).collect();
        format!("{}{sign}{}", self.field, words.join("|"))
    }
}

/// Members of the dependency graph. Every key has one entry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Goal(Goal),
    /// An atom of a routine takes a wanted word.
    Value(usize, Atom, Want),
    /// A routine is running.
    Entry(usize),
}

impl Item {
    fn key(&self) -> String {
        match self {
            Self::Goal(g) => g.key(),
            Self::Entry(base) => format!("routine:{base}"),
            Self::Value(base, atom, want) => {
                let sign = if want.member { "=" } else { "!=" };
                let words: Vec<_> = want.words.iter().map(u16::to_string).collect();
                let atom = match atom {
                    Word(n) => format!("word:{n}"),
                    Input(i) => format!("input:{i}"),
                    Global { slot, at } => format!("global:{slot}@{at}"),
                    Ref(id) => format!("ref:{id}"),
                    Atom::Result(pc) => format!("result:{pc}"),
                };
                format!("{base}/{atom}{sign}{}", words.join("|"))
            }
        }
    }
}

pub(super) struct Graph<'a> {
    r: &'a Resolver<'a>,
    tables: Option<&'a Tables<'a>>,
    conditions: Conditions<'a>,
    formulas: Vec<usize>,
    tested: BTreeMap<usize, BTreeSet<Goal>>,
    pending: Vec<Item>,
}

impl<'a> Graph<'a> {
    pub fn new(r: &'a Resolver<'a>, tables: Option<&'a Tables<'a>>) -> Self {
        Self {
            r,
            tables,
            conditions: Conditions::new(r.functions),
            formulas: Vec::new(),
            tested: BTreeMap::new(),
            pending: Vec::new(),
        }
    }

    fn need(&mut self, item: Item) -> String {
        let key = item.key();
        self.pending.push(item);
        key
    }

    /// One alternative at a code location: its condition, the routine that
    /// must be running, and further requirements.
    fn step(&mut self, (base, pc): Site, condition: usize, needs: Vec<Item>) -> Value {
        self.formulas.push(condition);
        let mut keys = vec![self.need(Item::Entry(base))];
        keys.extend(needs.into_iter().map(|n| self.need(n)));
        json!({"routine":base,"pc":pc,"condition":condition,"needs":keys})
    }

    /// Whether an operand can equal a word, with the requirement when it varies.
    fn operand(&self, base: usize, atom: Atom, word: u16) -> Option<Vec<Item>> {
        if let Word(n) = atom {
            return (n == word).then(Vec::new);
        }
        let values = self.r.values(base, atom);
        (values.open || values.words.contains_key(&word))
            .then(|| vec![Item::Value(base, atom, Want::is(word))])
    }

    fn goal(&mut self, goal: &Goal) -> Value {
        let mut ways = Vec::new();
        if self
            .initial(goal.field)
            .is_some_and(|w| goal.want.accepts(w))
        {
            ways.push(json!({"initial":true}));
        }
        for (&base, f) in self.r.functions {
            for e in &f.effects {
                let args = &e.args;
                let selected = match (&e.op, goal.field) {
                    (Op::StoreGlobal(slot), Field::Global(n)) if *slot == n => {
                        Some((vec![], Some(args[0])))
                    }
                    (Op::StoreVariable, Field::Global(n)) => self
                        .operand(base, args[0], u16::from(n) + 16)
                        .map(|needs| (needs, args.last().copied())),
                    (Op::SetAttribute | Op::ClearAttribute, Field::Attribute(o, n)) => {
                        let value = u16::from(e.op == Op::SetAttribute);
                        self.operand(base, args[0], o.into())
                            .zip(self.operand(base, args[1], n.into()))
                            .map(|(a, b)| ([a, b].concat(), Some(Word(value))))
                    }
                    (Op::StoreProperty, Field::Property(o, n)) => self
                        .operand(base, args[0], o.into())
                        .zip(self.operand(base, args[1], n.into()))
                        .map(|(a, b)| ([a, b].concat(), Some(args[2]))),
                    (Op::Move, Field::Parent(o)) => self
                        .operand(base, args[0], o.into())
                        .map(|needs| (needs, Some(args[1]))),
                    (Op::Remove, Field::Parent(o)) => self
                        .operand(base, args[0], o.into())
                        .map(|needs| (needs, Some(Word(0)))),
                    _ => None,
                };
                let Some((mut needs, Some(value))) = selected else {
                    continue;
                };
                match value {
                    Word(n) if !goal.want.accepts(n) => continue,
                    Word(_) => {}
                    // A saved copy returns a value the field already had.
                    Global { slot, .. } if goal.field == Field::Global(slot) => {
                        let condition = self.conditions.local(base, e.pc);
                        let mut way = self.step((base, e.pc), condition, vec![]);
                        way["restores"] = json!(true);
                        ways.push(way);
                        continue;
                    }
                    _ => {
                        let values = self.r.values(base, value);
                        if !values.open && !values.words.keys().any(|&w| goal.want.accepts(w)) {
                            continue;
                        }
                        needs.push(Item::Value(base, value, goal.want.clone()));
                    }
                }
                let condition = self.conditions.local(base, e.pc);
                ways.push(self.step((base, e.pc), condition, needs));
            }
        }
        json!({"any":ways})
    }

    fn initial(&self, field: Field) -> Option<u16> {
        self.r.layout.initial(field)
    }

    /// Commands, exits, timers and callers that run a routine.
    fn entry(&mut self, base: usize) -> Value {
        let mut ways = Vec::new();
        if Some(base) == self.r.layout.entry() {
            ways.push(json!({"start":true}));
        }
        let packed = (base / 2) as u16;
        // Bindings shared by several call sites form one alternative.
        let mut sites = BTreeMap::new();
        for &(caller, pc) in self.r.callers.get(&base).into_iter().flatten() {
            let bindings: BTreeSet<_> = self
                .r
                .calls
                .sites
                .get(&(caller, pc))
                .and_then(|v| v.words.get(&packed))
                .into_iter()
                .flatten()
                .copied()
                .collect();
            let mut direct = false;
            for via in bindings {
                let row = match via {
                    Via::Action(n) | Via::Preaction(n) => json!({"command":self.command(n),
                        "action":n,"before":matches!(via, Via::Preaction(_))}),
                    Via::Property { object, number } => {
                        json!({"handler":{"object":object,"property":number}})
                    }
                    Via::Exit { object, number } => self.exit(object, number),
                    Via::Queued { routine, pc } => {
                        let condition = self.conditions.local(routine, pc);
                        let step = self.step((routine, pc), condition, vec![]);
                        json!({"timer":step})
                    }
                    Via::Table(at) => json!({"table":at}),
                    Via::Variable(slot) => json!({"variable":slot}),
                    Via::Default(_) => continue,
                    Via::Literal | Via::Passed { .. } => {
                        direct = true;
                        continue;
                    }
                };
                sites
                    .entry(row.to_string())
                    .or_insert((row, vec![]))
                    .1
                    .push(pc);
            }
            if direct {
                let condition = self.conditions.local(caller, pc);
                ways.push(self.step((caller, pc), condition, vec![]));
            }
        }
        ways.extend(sites.into_values().map(|(mut row, calls)| {
            row["calls"] = json!(calls);
            row
        }));
        json!({"any":ways})
    }

    fn command(&self, action: u8) -> Vec<String> {
        let Some(t) = self.tables else {
            return Vec::new();
        };
        let rows = t.rows.iter().filter(|(_, row)| row[7] == action);
        rows.filter_map(|(verb, row)| t.template(*verb, row))
            .collect()
    }

    fn exit(&mut self, room: u8, number: u8) -> Value {
        let directions = self.tables.and_then(|t| t.directions.get(&number));
        let here = Goal {
            field: Field::Global(0),
            want: Want::is(room.into()),
        };
        json!({"exit":{"room":room,"directions":directions},"needs":[self.need(Item::Goal(here))]})
    }

    /// Sources of a wanted value at an atom.
    fn value(&mut self, base: usize, atom: Atom, want: &Want) -> Value {
        let f = &self.r.functions[&base];
        let next = |v| Item::Value(base, v, want.clone());
        let mut ways = Vec::new();
        match atom {
            Word(n) => {
                return json!({"holds":want.accepts(n)});
            }
            Global { slot, .. } => {
                let goal = Goal {
                    field: Field::Global(slot),
                    want: want.clone(),
                };
                return json!({"all":[self.need(Item::Goal(goal))]});
            }
            Input(i) => {
                for &(caller, pc) in self.r.callers.get(&base).into_iter().flatten() {
                    let args = &effect(&self.r.functions[&caller], pc).args[1..];
                    let v = super::bind(Input(i), args, &f.defaults);
                    if self.possible(caller, v, want) {
                        let condition = self.conditions.local(caller, pc);
                        let needs = match v {
                            Word(_) => vec![],
                            _ => vec![Item::Value(caller, v, want.clone())],
                        };
                        ways.push(self.step((caller, pc), condition, needs));
                    }
                }
            }
            Atom::Result(pc) => {
                let call = effect(f, pc);
                if call.op == Op::Random {
                    return json!({"random":pc});
                }
                let targets: Vec<_> = match (&call.op, call.args.first()) {
                    (Op::Call, Some(&Word(n))) => vec![2 * usize::from(n)],
                    (Op::Call, _) => self.r.calls.sites[&(base, pc)]
                        .words
                        .keys()
                        .map(|&n| 2 * usize::from(n))
                        .collect(),
                    _ => return json!({"unknown":pc}),
                };
                for target in targets {
                    let Some(g) = self.r.functions.get(&target) else {
                        continue;
                    };
                    for &block in g.blocks.keys() {
                        for (outcome, edge) in control::edges(g, block) {
                            let Edge::Return(v) = *edge else { continue };
                            if self.possible(target, v, want) {
                                let condition = self.conditions.edge(target, block, outcome);
                                let needs = match v {
                                    Word(_) => vec![],
                                    _ => vec![Item::Value(target, v, want.clone())],
                                };
                                ways.push(self.step((target, block), condition, needs));
                            }
                        }
                    }
                }
            }
            Ref(id) => {
                let def = &f.defs[&id];
                match (&def.op, def.args.as_slice()) {
                    (Op::Phi(_), args) => {
                        for &v in args.iter().filter(|&&v| v != atom) {
                            if self.possible(base, v, want) {
                                ways.push(json!({"needs":[self.need(next(v))]}));
                            }
                        }
                    }
                    (Op::Choose, &[_, _, a, b]) => {
                        for v in [a, b] {
                            if self.possible(base, v, want) {
                                ways.push(json!({"needs":[self.need(next(v))]}));
                            }
                        }
                    }
                    (Op::ByteAt, &[table, Word(0)]) => {
                        return match self.passages(base, def.pc, table, want) {
                            Some(ways) => json!({"any":ways}),
                            None => json!({"unknown":def.pc}),
                        };
                    }
                    (Op::Property, &[Word(object), Word(number)]) => {
                        if let (Ok(o), Ok(n)) = (object.try_into(), number.try_into()) {
                            let goal = Goal {
                                field: Field::Property(o, n),
                                want: want.clone(),
                            };
                            return json!({"all":[self.need(Item::Goal(goal))]});
                        }
                    }
                    (Op::Parent, &[Word(object)]) => {
                        if let Ok(o @ 1..) = object.try_into() {
                            let goal = Goal {
                                field: Field::Parent(o),
                                want: want.clone(),
                            };
                            return json!({"all":[self.need(Item::Goal(goal))]});
                        }
                    }
                    _ => return json!({"unknown":def.pc}),
                }
            }
        }
        if ways.is_empty() {
            return json!({"unknown":base});
        }
        json!({"any":ways})
    }

    fn possible(&self, base: usize, atom: Atom, want: &Want) -> bool {
        if let Word(n) = atom {
            return want.accepts(n);
        }
        let values = self.r.values(base, atom);
        values.open || values.words.keys().any(|&w| want.accepts(w))
    }

    /// Exits whose first byte supplies the wanted room.
    fn passages(&mut self, base: usize, pc: usize, table: Atom, want: &Want) -> Option<Vec<Value>> {
        let f = &self.r.functions[&base];
        let is_exit = matches!(table, Ref(id) if f.defs[&id].op == Op::PropertyAddress);
        let t = self.tables.filter(|_| is_exit)?;
        let length = self.r.length(base, pc, table);
        // The flag tested on the door byte of the same record.
        let open = f.defs.values().find_map(|d| match (&d.op, &d.args[..]) {
            (Op::Attribute, &[Ref(door), Word(bit)])
                if f.defs[&door].op == Op::ByteAt && f.defs[&door].args == [table, Word(1)] =>
            {
                u8::try_from(bit).ok()
            }
            _ => None,
        });
        let mut ways = Vec::new();
        for p in &self.r.layout.properties {
            if !t.directions.contains_key(&p.number)
                || length.is_some_and(|n| usize::from(n) != p.data.len())
            {
                continue;
            }
            let (to, needs) = match Passage::decode(&p.data) {
                Some(Passage::Open { to }) => (to, None),
                Some(Passage::Flag { to, global }) => (to, Some(Field::Global(global))),
                Some(Passage::Door { to, door }) => {
                    (to, open.map(|bit| Field::Attribute(door, bit)))
                }
                _ => continue,
            };
            if !want.accepts(to.into()) {
                continue;
            }
            let mut row = self.exit(p.object, p.number);
            if let Some(field) = needs {
                let want = Want {
                    words: BTreeSet::from([0]),
                    member: false,
                };
                let key = self.need(Item::Goal(Goal { field, want }));
                row["needs"].as_array_mut().unwrap().push(json!(key));
            }
            ways.push(row);
        }
        Some(ways)
    }

    /// Goals named by the tests of a formula.
    fn tests(&self, formula: usize) -> BTreeSet<Goal> {
        let mut goals = BTreeSet::new();
        for node in self.conditions.export(vec![formula]).values() {
            let Node::Test { value, nonzero } = **node else {
                continue;
            };
            let zero = |member| Want {
                words: BTreeSet::from([0]),
                member,
            };
            let literal = |id: usize| match self.conditions.get(id) {
                Node::Word(n) => Some(*n),
                _ => None,
            };
            let field = |id: usize| match self.conditions.get(id) {
                Node::Global { slot, .. } => Some(Field::Global(*slot)),
                Node::Apply { op, args, .. } => {
                    let first = u8::try_from(literal(*args.first()?)?).ok()?;
                    let second = args.get(1).and_then(|&a| literal(a)?.try_into().ok());
                    match op {
                        Op::Attribute => Some(Field::Attribute(first, second?)),
                        Op::Property => Some(Field::Property(first, second?)),
                        Op::Parent => Some(Field::Parent(first)),
                        _ => None,
                    }
                }
                _ => None,
            };
            let goal = match self.conditions.get(value) {
                Node::Apply {
                    op: Op::EqAny,
                    args,
                    ..
                } => field(args[0])
                    .zip(
                        args[1..]
                            .iter()
                            .map(|&a| literal(a))
                            .collect::<Option<BTreeSet<_>>>(),
                    )
                    .map(|(field, words)| Goal {
                        field,
                        want: Want {
                            words,
                            member: nonzero,
                        },
                    }),
                Node::Apply {
                    op: Op::Inside,
                    args,
                    ..
                } => literal(args[0]).zip(literal(args[1])).and_then(|(o, to)| {
                    Some(Goal {
                        field: Field::Parent(o.try_into().ok()?),
                        want: Want {
                            words: BTreeSet::from([to]),
                            member: nonzero,
                        },
                    })
                }),
                _ => field(value).map(|field| Goal {
                    field,
                    want: zero(!nonzero),
                }),
            };
            goals.extend(goal);
        }
        goals
    }

    /// Expand a goal. Conditions name further goals, followed when deep.
    pub fn explain(mut self, goal: &Goal, deep: bool) -> Value {
        let mut graph = BTreeMap::new();
        let mut open = BTreeSet::new();
        self.pending.push(Item::Goal(goal.clone()));
        let mut first = true;
        while let Some(item) = self.pending.pop() {
            let key = item.key();
            if graph.contains_key(&key) {
                continue;
            }
            let row = match &item {
                Item::Goal(goal) if first || deep => self.goal(goal),
                Item::Goal(goal) => {
                    open.insert(goal.key());
                    continue;
                }
                Item::Value(base, atom, want) => self.value(*base, *atom, want),
                Item::Entry(base) => self.entry(*base),
            };
            first = false;
            graph.insert(key, row);
            for formula in std::mem::take(&mut self.formulas) {
                if self.tested.contains_key(&formula) {
                    continue;
                }
                let goals = self.tests(formula);
                if deep {
                    self.pending.extend(goals.iter().cloned().map(Item::Goal));
                }
                self.tested.insert(formula, goals);
            }
        }
        let tests: BTreeMap<_, Vec<_>> = self
            .tested
            .iter()
            .filter(|(_, goals)| !goals.is_empty())
            .map(|(&id, goals)| (id, goals.iter().map(Goal::key).collect()))
            .collect();
        let formulas = self.tested.keys().copied().collect();
        let actions = self.tables.map_or(0, |t| t.actions.len());
        let commands: BTreeMap<_, _> = (0..actions as u8)
            .map(|n| (n, self.command(n)))
            .filter(|(_, forms)| !forms.is_empty())
            .collect();
        let roles = Roles::new(self.r.functions, self.r);
        json!({"goal":goal.key(),"roles":roles,"commands":commands,"graph":graph,"unexpanded":open,"tests":tests,
            "nodes":self.conditions.export(formulas)})
    }
}

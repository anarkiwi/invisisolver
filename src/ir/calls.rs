//! Call targets recovered by searching backward from each call operand.
use super::{
    Program,
    ssa::{
        Edge, Function, Op, Value as Atom,
        Value::{Global, Input, Ref, Result as Output, Word},
    },
    why::Field,
};
use crate::{Vm, dis, grammar::properties, syntax::Tables};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
};

/// The datum binding a routine to a call site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Via {
    /// An operand of the calling instruction.
    Literal,
    Action(u8),
    Preaction(u8),
    Property {
        object: u8,
        number: u8,
    },
    Exit {
        object: u8,
        number: u8,
    },
    Default(u8),
    Variable(u8),
    Table(usize),
    /// A literal passed by this call or stored by this instruction.
    Passed {
        routine: usize,
        pc: usize,
    },
    /// As above, after a stop in a queue or other table.
    Queued {
        routine: usize,
        pc: usize,
    },
}

/// Words a value can take. Open sets have a source outside the analysis.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Values {
    pub words: BTreeMap<u16, BTreeSet<Via>>,
    pub open: bool,
}

pub(super) type Site = (usize, usize);

/// Targets of every call by routine and instruction.
#[derive(Default)]
pub(super) struct Calls {
    pub sites: BTreeMap<Site, Values>,
}

impl Calls {
    /// Count observed targets and record any the graph misses.
    pub fn check(&self, observed: &super::Calls, checks: &mut Value) {
        let mut known = BTreeMap::<usize, BTreeSet<usize>>::new();
        for (&(_, pc), values) in &self.sites {
            known
                .entry(pc)
                .or_default()
                .extend(values.words.keys().map(|&w| 2 * usize::from(w)));
        }
        let mut count = 0;
        for (&pc, targets) in observed {
            for &target in targets {
                if known.get(&pc).is_some_and(|k| k.contains(&target)) {
                    count += 1;
                } else {
                    let row = json!({"pc":pc,"unpredicted_call":target});
                    checks["mismatches"].as_array_mut().unwrap().push(row);
                }
            }
        }
        checks["calls"] = json!(count);
    }

    fn literal(values: &Values) -> bool {
        values.words.len() == 1
            && values
                .words
                .values()
                .all(|via| via.iter().eq([&Via::Literal]))
    }

    /// Routines reached through a computed address.
    pub fn indirect(&self) -> impl Iterator<Item = usize> + '_ {
        let sites = self.sites.values().filter(|v| !Self::literal(v));
        sites.flat_map(|v| v.words.keys().map(|&w| 2 * usize::from(w)))
    }

    /// Add predicted targets and the sites that have no others.
    pub fn extend(&self, targets: &mut super::Targets) {
        let mut open = BTreeSet::new();
        for (&(_, pc), v) in &self.sites {
            let known = targets.known.entry(pc).or_default();
            known.extend(v.words.keys().map(|&w| 2 * usize::from(w)));
            targets.closed.insert(pc);
            if v.open {
                open.insert(pc);
            }
        }
        targets.closed.retain(|pc| !open.contains(pc));
    }

    /// Indirect sites with the bindings of each target.
    pub fn report(&self) -> Value {
        let rows = self
            .sites
            .iter()
            .filter(|(_, v)| v.open || !Self::literal(v));
        rows.map(|(&(routine, pc), v)| {
            let targets = v
                .words
                .iter()
                .map(|(&w, via)| (2 * usize::from(w), via))
                .collect::<BTreeMap<_, _>>();
            json!({"routine":routine,"pc":pc,"open":v.open,"targets":targets})
        })
        .collect()
    }
}

pub(super) struct Property {
    pub object: u8,
    pub number: u8,
    pub data: Vec<u8>,
}

/// Fixed story data used to interpret loads.
pub(super) struct Layout {
    story: Vec<u8>,
    globals: usize,
    /// End of the object and property tables.
    data: usize,
    pub properties: Vec<Property>,
    pub objects: usize,
    tables: Vec<(usize, Vec<Via>)>,
    /// Property numbers of directions, which an unresolved player choice selects.
    directions: Option<BTreeSet<u16>>,
}

fn word(s: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*s.get(at)?, *s.get(at + 1)?]))
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Layout {
    pub fn new(vm: &Vm, story: &[u8], grammar: Option<&Tables>) -> Self {
        let objects = crate::novelty::World::read(story).map_or(0, |w| w.objects.len() / 9);
        let data = (1..=objects as u8)
            .map(|object| {
                let at = usize::from(word(story, crate::entry(story, object) + 7).unwrap());
                let sizes = properties(story, crate::entry(story, object)).map(|p| 1 + p.1.len());
                at + 2 + 2 * usize::from(story[at]) + sizes.sum::<usize>()
            })
            .max()
            .unwrap_or(64);
        let properties = (1..=objects as u8)
            .flat_map(|object| {
                let mut seen = BTreeSet::new();
                properties(story, crate::entry(story, object))
                    .filter(move |p| seen.insert(p.0))
                    .map(move |(number, data)| Property {
                        object,
                        number,
                        data: data.to_vec(),
                    })
            })
            .collect();
        let tables = grammar.map_or_else(Vec::new, |g| {
            let ids = 0..g.actions.len() as u8;
            vec![
                (g.at, ids.clone().map(Via::Action).collect()),
                (
                    g.at + 2 * g.actions.len(),
                    ids.map(Via::Preaction).collect(),
                ),
            ]
        });
        Self {
            story: story.to_vec(),
            globals: vm.globals_base(),
            data,
            properties,
            objects,
            tables,
            directions: grammar.map(|g| g.directions.keys().map(|&d| d.into()).collect()),
        }
    }

    /// Starting value of a field.
    pub fn initial(&self, field: Field) -> Option<u16> {
        let entry = |object| crate::entry(&self.story, object);
        match field {
            Field::Global(slot) => Some(self.global(slot)),
            Field::Parent(o) => self.story.get(entry(o) + 4).map(|&n| n.into()),
            Field::Attribute(o, n) => {
                let byte = self.story.get(entry(o) + usize::from(n / 8))?;
                Some(u16::from(byte & (128 >> (n % 8)) != 0))
            }
            Field::Property(o, n) => {
                let mut found = self.properties.iter();
                match found.find(|p| (p.object, p.number) == (o, n))?.data[..] {
                    [n] => Some(n.into()),
                    [a, b] => Some(u16::from_be_bytes([a, b])),
                    _ => None,
                }
            }
        }
    }

    pub fn entry(&self) -> Option<usize> {
        entry(&self.story)
    }

    /// Address of the action table, when the grammar was found.
    pub fn actions(&self) -> Option<usize> {
        self.tables.first().map(|t| t.0)
    }

    pub fn global(&self, slot: u8) -> u16 {
        word(&self.story, self.globals + 2 * usize::from(slot)).unwrap()
    }

    /// Whether an address lies past the objects and before code. Tables can
    /// occupy the slots of unused globals.
    fn table(&self, at: usize) -> bool {
        at >= self.data && word(&self.story, 4).is_some_and(|high| at < high.into())
    }

    /// A header that can start a routine at a packed address.
    pub fn routine(&self, packed: u16) -> Option<usize> {
        let base = 2 * usize::from(packed);
        let high = usize::from(word(&self.story, 4)?);
        let locals = usize::from(*self.story.get(base)?);
        (base >= high.max(64) && locals <= 15 && base + 1 + 2 * locals < self.story.len())
            .then_some(base)
    }
}

/// Operand sets and table addresses needed while another answer is in progress.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Query {
    Exact(usize, Atom),
    Addresses(usize, Atom),
}

/// None marks an answer in progress.
type Answers = HashMap<Query, Option<Answer>>;

/// Words and, for addresses, the displaced words.
type Answer = (Rc<Values>, Rc<BTreeSet<u16>>);

/// Whether arithmetic has displaced the value on the way back.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Step {
    base: usize,
    atom: Atom,
    shifted: bool,
}

#[derive(Default)]
struct Search {
    seen: BTreeSet<Step>,
    globals: BTreeSet<(u8, bool)>,
    cells: BTreeSet<Site>,
    values: Values,
    shifted: BTreeSet<u16>,
}

pub(super) struct Resolver<'a> {
    pub functions: &'a Program,
    pub layout: &'a Layout,
    pub calls: &'a Calls,
    pub callers: BTreeMap<usize, BTreeSet<Site>>,
    stores: BTreeMap<u8, Vec<Site>>,
    words: Vec<Site>,
    /// Largest constant offset applied to each table held in a global.
    extents: BTreeMap<u16, u16>,
    /// Answers from the last pass stand in for cyclic queries. Passes only add words.
    previous: Answers,
    current: RefCell<Answers>,
}

pub(super) fn effect(f: &Function, pc: usize) -> &super::ssa::Expr {
    f.effects.iter().find(|e| e.pc == pc).unwrap()
}

impl<'a> Resolver<'a> {
    pub fn new(functions: &'a Program, layout: &'a Layout, calls: &'a Calls) -> Self {
        let mut callers = BTreeMap::<_, BTreeSet<_>>::new();
        let mut stores = BTreeMap::<_, Vec<_>>::new();
        let mut words = Vec::new();
        let mut extents = BTreeMap::new();
        for (&base, f) in functions {
            for def in f.defs.values() {
                if let (Op::Add, &[Global { slot, .. }, Word(offset)]) =
                    (&def.op, def.args.as_slice())
                {
                    let at = layout.globals + 2 * usize::from(slot);
                    let root = word(&layout.story, at).unwrap();
                    let extent = extents.entry(root).or_default();
                    *extent = offset.max(*extent);
                }
            }
            for e in &f.effects {
                match e.op {
                    Op::Call => {
                        if let Word(packed) = e.args[0] {
                            callers
                                .entry(2 * usize::from(packed))
                                .or_default()
                                .insert((base, e.pc));
                        }
                    }
                    Op::StoreGlobal(slot) => stores.entry(slot).or_default().push((base, e.pc)),
                    Op::StoreWord => words.push((base, e.pc)),
                    _ => {}
                }
            }
        }
        for (&site, values) in &calls.sites {
            for &packed in values.words.keys() {
                callers
                    .entry(2 * usize::from(packed))
                    .or_default()
                    .insert(site);
            }
        }
        Self {
            functions,
            layout,
            calls,
            callers,
            stores,
            words,
            extents,
            previous: Answers::new(),
            current: RefCell::default(),
        }
    }

    pub fn values(&self, base: usize, atom: Atom) -> Rc<Values> {
        self.answer(Query::Exact(base, atom)).0
    }

    fn search(&self, base: usize, atom: Atom) -> Values {
        let mut search = Search::default();
        self.visit(&mut search, base, atom, false, Via::Literal);
        search.values.open |= !search.shifted.is_empty();
        search.values
    }

    /// Constant words, or None when any source is open.
    pub fn exact(&self, base: usize, atom: Atom) -> Option<BTreeSet<u16>> {
        if let Word(n) = atom {
            return Some(BTreeSet::from([n]));
        }
        let (values, _) = self.answer(Query::Exact(base, atom));
        (!values.open).then(|| values.words.keys().copied().collect())
    }

    fn answer(&self, query: Query) -> Answer {
        if let Some(known) = self.current.borrow().get(&query) {
            let known = known.as_ref();
            let last = || self.previous.get(&query).and_then(Option::as_ref);
            return known.or_else(last).cloned().unwrap_or_default();
        }
        self.current.borrow_mut().insert(query, None);
        let (values, shifted) = match query {
            Query::Exact(base, atom) => (self.search(base, atom), BTreeSet::new()),
            Query::Addresses(base, atom) => {
                let mut search = Search::default();
                self.pointers(&mut search, base, atom, false);
                (search.values, search.shifted)
            }
        };
        let answer = (Rc::new(values), Rc::new(shifted));
        self.current
            .borrow_mut()
            .insert(query, Some(answer.clone()));
        answer
    }

    fn leaf(&self, s: &mut Search, value: u16, shifted: bool, via: Via) {
        if shifted {
            s.shifted.insert(value);
        } else {
            s.values.words.entry(value).or_default().insert(via);
        }
    }

    fn visit(&self, s: &mut Search, base: usize, atom: Atom, shifted: bool, via: Via) {
        if let Word(value) = atom {
            return self.leaf(s, value, shifted, via);
        }
        if !s.seen.insert(Step {
            base,
            atom,
            shifted,
        }) {
            return;
        }
        let f = &self.functions[&base];
        match atom {
            Word(_) => {}
            Input(i) => {
                let i = usize::from(i);
                let Some(callers) = self.callers.get(&base) else {
                    s.values.open = true;
                    return;
                };
                for &(caller, pc) in callers {
                    let args = &effect(&self.functions[&caller], pc).args[1..];
                    let arg = args.get(i).copied().unwrap_or(Word(f.defaults[i]));
                    let via = match via {
                        Via::Queued { .. } => Via::Queued {
                            routine: caller,
                            pc,
                        },
                        _ => Via::Passed {
                            routine: caller,
                            pc,
                        },
                    };
                    self.visit(s, caller, arg, shifted, via);
                }
            }
            Global { slot, .. } => {
                if !s.globals.insert((slot, shifted)) {
                    return;
                }
                let at = self.layout.globals + 2 * usize::from(slot);
                self.leaf(
                    s,
                    word(&self.layout.story, at).unwrap(),
                    shifted,
                    Via::Variable(slot),
                );
                for &(routine, pc) in self.stores.get(&slot).into_iter().flatten() {
                    let value = effect(&self.functions[&routine], pc).args[0];
                    self.visit(s, routine, value, shifted, Via::Passed { routine, pc });
                }
            }
            Output(pc) => {
                let call = effect(f, pc);
                let target = match call.args.first() {
                    Some(&Word(packed)) if call.op == Op::Call => {
                        self.functions.get_key_value(&(2 * usize::from(packed)))
                    }
                    _ => None,
                };
                let Some((&target, g)) = target else {
                    s.values.open = true;
                    return;
                };
                for value in returns(g) {
                    self.visit(s, target, value, shifted, via);
                }
            }
            Ref(id) => self.definition(s, base, id, shifted, via),
        }
    }

    fn definition(&self, s: &mut Search, base: usize, id: usize, shifted: bool, via: Via) {
        let def = &self.functions[&base].defs[&id];
        match (&def.op, def.args.as_slice()) {
            (Op::Phi(_), args) => {
                for &arg in args {
                    self.visit(s, base, arg, shifted, via);
                }
            }
            (Op::Choose, &[_, _, value, old]) => {
                self.visit(s, base, value, shifted, via);
                self.visit(s, base, old, shifted, via);
            }
            (Op::Add | Op::Sub, &[a, b]) => {
                self.visit(s, base, a, true, via);
                self.visit(s, base, b, true, via);
            }
            (op, _) if op.is_predicate() => {
                self.leaf(s, 0, shifted, via);
                self.leaf(s, 1, shifted, via);
            }
            (Op::Property, &[object, number]) => {
                self.property(s, base, object, number, shifted);
            }
            (Op::WordAt, &[table, index]) => self.load(s, base, def.pc, table, index, shifted),
            _ => s.values.open = true,
        }
    }

    fn property(&self, s: &mut Search, base: usize, object: Atom, number: Atom, shifted: bool) {
        let Some(numbers) = self.exact(base, number) else {
            s.values.open = true;
            return;
        };
        let objects = match object {
            Word(n) => Some(n),
            _ => None,
        };
        for p in &self.layout.properties {
            if !numbers.contains(&p.number.into())
                || objects.is_some_and(|n| n != u16::from(p.object))
            {
                continue;
            }
            let value = match p.data[..] {
                [value] => value.into(),
                [hi, lo] => u16::from_be_bytes([hi, lo]),
                _ => continue,
            };
            let via = Via::Property {
                object: p.object,
                number: p.number,
            };
            self.leaf(s, value, shifted, via);
        }
        for &number in &numbers {
            let at = usize::from(word(&self.layout.story, 10).unwrap()) + 2 * usize::from(number);
            let value = word(&self.layout.story, at.wrapping_sub(2)).unwrap_or(0);
            self.leaf(s, value, shifted, Via::Default(number as u8));
        }
        for (&routine, f) in self.functions {
            for e in f.effects.iter().filter(|e| e.op == Op::StoreProperty) {
                let hit = match e.args[1] {
                    Word(n) => numbers.contains(&n),
                    _ => true,
                };
                if hit && s.cells.insert((routine, e.pc)) {
                    let via = Via::Passed { routine, pc: e.pc };
                    self.visit(s, routine, e.args[2], shifted, via);
                }
            }
        }
    }

    /// The property length required by a test before the load, if any.
    pub fn length(&self, base: usize, pc: usize, address: Atom) -> Option<u16> {
        let f = &self.functions[&base];
        let (_, block) = f.blocks.range(..=pc).next_back()?;
        let last = block.last()?;
        f.guards.get(last)?.iter().find_map(|&(test, truth)| {
            let Ref(id) = f.tests.get(&test)?.value else {
                return None;
            };
            let (Op::EqAny, &[Ref(length), Word(n)], true) =
                (&f.defs[&id].op, f.defs[&id].args.as_slice(), truth)
            else {
                return None;
            };
            let length = &f.defs[&length];
            (length.op == Op::PropertyLength && length.args[0] == address).then_some(n)
        })
    }

    fn load(
        &self,
        s: &mut Search,
        base: usize,
        pc: usize,
        table: Atom,
        index: Atom,
        shifted: bool,
    ) {
        let index = self.exact(base, index);
        if let Ref(id) = table
            && let def = &self.functions[&base].defs[&id]
            && def.op == Op::PropertyAddress
        {
            let numbers = self
                .exact(base, def.args[1])
                .or_else(|| self.layout.directions.clone());
            let length = self.length(base, pc, table);
            for p in &self.layout.properties {
                if numbers
                    .as_ref()
                    .is_some_and(|n| !n.contains(&p.number.into()))
                    || length.is_some_and(|n| usize::from(n) != p.data.len())
                {
                    continue;
                }
                let (object, number) = (p.object, p.number);
                let via = match p.data[..] {
                    [_, _, 0] => Via::Exit { object, number },
                    _ => Via::Property { object, number },
                };
                for &i in index.iter().flatten() {
                    if let Some(value) = word(&p.data, 2 * usize::from(i)) {
                        self.leaf(s, value, shifted, via);
                    }
                }
            }
            s.values.open |= index.is_none();
            return;
        }
        let (addresses, displaced, stride) = self.addresses(base, table);
        s.values.open |= index.is_none()
            || self.answer(Query::Addresses(base, table)).0.open
            || addresses.is_empty() && displaced.is_empty()
            || displaced.iter().any(|at| !self.extents.contains_key(at));
        for &at in &addresses {
            let at = usize::from(at);
            if let Some((_, entries)) = self.layout.tables.iter().find(|t| t.0 == at) {
                for (i, &via) in entries.iter().enumerate() {
                    if index.as_ref().is_none_or(|x| x.contains(&(i as u16))) {
                        let value = word(&self.layout.story, at + 2 * i).unwrap();
                        self.leaf(s, value, shifted, via);
                    }
                }
                continue;
            }
            for &i in index.iter().flatten() {
                let at = at + 2 * usize::from(i);
                if let Some(value) = word(&self.layout.story, at) {
                    self.leaf(s, value, shifted, Via::Table(at));
                }
            }
            s.values.open |= index.is_none();
        }
        for (&at, &extent) in displaced
            .iter()
            .filter_map(|at| self.extents.get_key_value(at))
        {
            for offset in (0..usize::from(extent)).step_by(stride) {
                for &i in index.iter().flatten() {
                    let at = usize::from(at) + offset + 2 * usize::from(i);
                    if let Some(value) = word(&self.layout.story, at) {
                        self.leaf(s, value, shifted, Via::Table(at));
                    }
                }
            }
        }
        for &(routine, pc) in &self.words {
            let args = &effect(&self.functions[&routine], pc).args;
            if let (Some(a), Some(b)) = (&index, self.exact(routine, args[1]))
                && a.is_disjoint(&b)
            {
                continue;
            }
            let hit = self.overlap((base, table), (routine, args[0]));
            if hit && s.cells.insert((routine, pc)) {
                self.visit(s, routine, args[2], shifted, Via::Queued { routine, pc });
            }
        }
    }

    /// Whether two pointers can designate the same table. Undisplaced pointers
    /// meet only at a common address.
    pub fn overlap(&self, (a, left): (usize, Atom), (b, right): (usize, Atom)) -> bool {
        let (exact, moved, _) = self.addresses(a, left);
        let (other, shifted, _) = self.addresses(b, right);
        !exact.is_disjoint(&other)
            || !moved.is_disjoint(&other)
            || !shifted.is_disjoint(&exact)
            || !moved.is_disjoint(&shifted)
    }

    /// Literal table addresses, separated by whether an offset was applied, and
    /// the common divisor of the constant offsets.
    fn addresses(&self, base: usize, table: Atom) -> (BTreeSet<u16>, BTreeSet<u16>, usize) {
        let (values, shifted) = self.answer(Query::Addresses(base, table));
        let is_table = |w: &u16| self.layout.table(usize::from(*w));
        let (moved, offsets): (BTreeSet<_>, BTreeSet<_>) =
            shifted.iter().copied().partition(is_table);
        let stride = offsets.into_iter().fold(0, |a, b| gcd(a, b.into()));
        let exact = values.words.keys().copied().filter(is_table).collect();
        (exact, moved, stride.max(1))
    }

    /// Follow copies and offsets. Loads of nested tables use their fixed contents.
    fn pointers(&self, s: &mut Search, base: usize, atom: Atom, shifted: bool) {
        if let Ref(id) = atom {
            let def = &self.functions[&base].defs[&id];
            if let (Op::WordAt, &[table, index]) = (&def.op, def.args.as_slice()) {
                if !s.seen.insert(Step {
                    base,
                    atom,
                    shifted,
                }) {
                    return;
                }
                let (tables, ..) = self.addresses(base, table);
                for i in self.exact(base, index).into_iter().flatten() {
                    for &at in &tables {
                        let at = usize::from(at) + 2 * usize::from(i);
                        if let Some(value) = word(&self.layout.story, at) {
                            self.leaf(s, value, shifted, Via::Table(at));
                        }
                    }
                }
                return;
            }
        }
        self.visit(s, base, atom, shifted, Via::Literal);
    }

    /// Repeat a computation until its cyclic queries reach their fixed point.
    pub fn stable<T>(&mut self, compute: impl Fn(&Self) -> T) -> T {
        loop {
            let result = compute(self);
            let current = std::mem::take(self.current.get_mut());
            if current == self.previous {
                return result;
            }
            self.previous = current;
        }
    }

    /// Count observed writes inside closed and open value sets, and record those
    /// at unknown sites or outside a closed set.
    pub fn check(&self, writes: &BTreeMap<usize, BTreeSet<u16>>) -> ([usize; 2], Vec<Value>) {
        let mut sites = BTreeMap::<usize, Vec<(usize, Option<Atom>)>>::new();
        for (&base, f) in self.functions {
            for e in &f.effects {
                let value = match e.op {
                    Op::StoreGlobal(_) => Some(e.args[0]),
                    Op::Move => Some(e.args[1]),
                    Op::StoreProperty | Op::StoreWord => Some(e.args[2]),
                    _ => None,
                };
                sites.entry(e.pc).or_default().push((base, value));
            }
        }
        let mut counts = [0; 2];
        let mut failures = Vec::new();
        for (pc, seen) in writes {
            let Some(rows) = sites.get(pc) else {
                failures.push(json!({"pc":pc,"unlifted_write":seen}));
                continue;
            };
            for &after in seen {
                let mut open = false;
                let known = rows.iter().any(|&(base, value)| {
                    value.is_none_or(|v| {
                        let values = self.values(base, v);
                        open |= values.open;
                        values.words.contains_key(&after)
                    })
                });
                if known || open {
                    counts[usize::from(open)] += 1;
                } else {
                    failures.push(json!({"pc":pc,"unpredicted_value":after}));
                }
            }
        }
        (counts, failures)
    }

    fn resolve(&mut self) -> Calls {
        self.stable(Self::pass)
    }

    fn pass(&self) -> Calls {
        let mut calls = Calls::default();
        for (&base, f) in self.functions {
            for e in f.effects.iter().filter(|e| e.op == Op::Call) {
                let mut values = Values::clone(&self.values(base, e.args[0]));
                values
                    .words
                    .retain(|&packed, _| self.layout.routine(packed).is_some());
                calls.sites.insert((base, e.pc), values);
            }
        }
        calls
    }
}

/// Every value a routine can return.
pub(super) fn returns(f: &Function) -> impl Iterator<Item = Atom> {
    f.exits
        .values()
        .chain(f.tests.values().map(|t| &t.taken))
        .filter_map(|edge| match edge {
            Edge::Return(v) => Some(*v),
            _ => None,
        })
}

/// The routine holding the initial instruction, when it has a plain header.
pub(super) fn entry(story: &[u8]) -> Option<usize> {
    let base = usize::from(word(story, 6)?).checked_sub(1)?;
    (base >= 64 && story[base] == 0 && dis::entry_pc(story, base) == base + 1).then_some(base)
}

/// Lift every routine reachable from the roots through resolved calls.
pub(super) fn close(
    vm: &Vm,
    story: &[u8],
    layout: &Layout,
    mut roots: BTreeSet<usize>,
) -> anyhow::Result<(Program, BTreeMap<usize, String>, Calls)> {
    roots.extend(entry(story));
    let mut calls = Calls::default();
    loop {
        let list = roots.iter().copied().collect::<Vec<_>>();
        let (functions, opaque) =
            super::program(vm, story, &list, &super::Targets::default(), false)?;
        let next = Resolver::new(&functions, layout, &calls).resolve();
        let size = |c: &Calls| c.sites.values().map(|v| v.words.len()).sum::<usize>();
        let before = (roots.len(), size(&calls));
        roots.extend(
            next.sites
                .values()
                .flat_map(|v| v.words.keys())
                .map(|&packed| 2 * usize::from(packed)),
        );
        let after = (roots.len(), size(&next));
        calls = next;
        if before == after {
            return Ok((functions, opaque, calls));
        }
    }
}

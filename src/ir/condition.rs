//! Reachability formulas over routine inputs and memory, expanded through joins and calls.
use super::{
    Program, control,
    ssa::{Edge, Function, Op, Value as Atom, Value::Word},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) type Id = usize;

/// Shared terms and formulas. Empty All is true and empty Any is false.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Node {
    Word(u16),
    Input(u8),
    Global { slot: u8, at: usize },
    Apply { op: Op, at: usize, args: Vec<Id> },
    Loop { at: usize },
    Test { value: Id, nonzero: bool },
    All(Vec<Id>),
    Any(Vec<Id>),
}

/// A routine with each input bound to an atom of another scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Scope {
    base: usize,
    inputs: Option<Vec<(usize, Atom)>>,
}

/// Scope, block, branch outcome and the value supplied along that edge.
type Source = (usize, usize, Option<bool>, Atom);
type Query = (usize, Atom, BTreeSet<u16>, bool);

pub(super) struct Conditions<'a> {
    functions: &'a Program,
    component: BTreeMap<usize, usize>,
    nodes: Vec<Node>,
    index: HashMap<Node, Id>,
    scopes: Vec<Scope>,
    known: HashMap<Scope, usize>,
    blocks: HashMap<(usize, usize), Id>,
    queries: HashMap<Query, Id>,
}

fn callee(f: &Function, pc: usize) -> Option<(usize, &[Atom])> {
    let call = f.effects.iter().find(|e| e.pc == pc && e.op == Op::Call)?;
    let Word(packed) = call.args[0] else {
        return None;
    };
    Some((2 * usize::from(packed), &call.args[1..]))
}

/// Strongly connected direct calls stay unexpanded.
fn components(functions: &Program) -> BTreeMap<usize, usize> {
    use petgraph::{algo::tarjan_scc, graph::DiGraph};
    let mut graph = DiGraph::new();
    let index: BTreeMap<_, _> = functions.keys().map(|&b| (b, graph.add_node(b))).collect();
    for (base, f) in functions {
        for e in f.effects.iter().filter(|e| e.op == Op::Call) {
            if let Word(packed) = e.args[0]
                && let Some(&to) = index.get(&(2 * usize::from(packed)))
            {
                graph.add_edge(index[base], to, ());
            }
        }
    }
    tarjan_scc(&graph)
        .into_iter()
        .enumerate()
        .flat_map(|(i, group)| group.into_iter().map(move |n| (n, i)))
        .map(|(n, i)| (graph[n], i))
        .collect()
}

impl<'a> Conditions<'a> {
    pub fn new(functions: &'a Program) -> Self {
        Self {
            functions,
            component: components(functions),
            nodes: Vec::new(),
            index: HashMap::new(),
            scopes: Vec::new(),
            known: HashMap::new(),
            blocks: HashMap::new(),
            queries: HashMap::new(),
        }
    }

    fn node(&mut self, node: Node) -> Id {
        if let Some(&id) = self.index.get(&node) {
            return id;
        }
        self.nodes.push(node.clone());
        self.index.insert(node, self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    fn truth(&mut self, value: bool) -> Id {
        self.node(if value {
            Node::All(vec![])
        } else {
            Node::Any(vec![])
        })
    }

    fn test(&mut self, value: Id, nonzero: bool) -> Id {
        self.node(Node::Test { value, nonzero })
    }

    /// Members of a formula of the given kind, or the formula itself.
    fn members(&self, id: Id, all: bool) -> Vec<Id> {
        match &self.nodes[id] {
            Node::All(ids) if all => ids.clone(),
            Node::Any(ids) if !all => ids.clone(),
            _ => vec![id],
        }
    }

    fn opposite(&self, id: Id) -> Option<Id> {
        let Node::Test { value, nonzero } = self.nodes[id] else {
            return None;
        };
        let nonzero = !nonzero;
        self.index.get(&Node::Test { value, nonzero }).copied()
    }

    /// Conjoin or disjoin, removing members decided by their siblings.
    fn join(&mut self, ids: impl IntoIterator<Item = Id>, all: bool) -> Id {
        let absorbing = self.truth(!all);
        let mut pending = ids.into_iter().collect::<Vec<_>>();
        let mut parts = BTreeSet::new();
        loop {
            for id in pending.drain(..) {
                parts.extend(self.members(id, all));
            }
            let opposed: BTreeSet<_> = parts.iter().filter_map(|&p| self.opposite(p)).collect();
            if parts.contains(&absorbing) || !parts.is_disjoint(&opposed) {
                return absorbing;
            }
            for &id in &parts {
                let inner = self.members(id, !all);
                if inner == [id] {
                    continue;
                }
                if inner.iter().any(|x| parts.contains(x)) {
                    pending.push(id);
                } else if inner.iter().any(|x| opposed.contains(x)) {
                    let kept = inner.into_iter().filter(|x| !opposed.contains(x)).collect();
                    pending.extend([id, self.rebuild(kept, !all)]);
                }
            }
            if pending.is_empty() {
                break;
            }
            // A replaced or redundant member never equals a rebuilt one.
            let stale: BTreeSet<_> = pending
                .iter()
                .copied()
                .filter(|id| parts.contains(id))
                .collect();
            parts.retain(|id| !stale.contains(id));
            pending.retain(|id| !stale.contains(id));
        }
        self.rebuild(parts.into_iter().collect(), all)
    }

    fn rebuild(&mut self, ids: Vec<Id>, all: bool) -> Id {
        match ids[..] {
            [id] => id,
            _ => self.node(if all { Node::All(ids) } else { Node::Any(ids) }),
        }
    }

    fn scope(&mut self, scope: Scope) -> usize {
        if let Some(&id) = self.known.get(&scope) {
            return id;
        }
        self.scopes.push(scope.clone());
        self.known.insert(scope, self.scopes.len() - 1);
        self.scopes.len() - 1
    }

    fn function(&self, scope: usize) -> &'a Function {
        &self.functions[&self.scopes[scope].base]
    }

    /// Follow bound inputs to the scope that supplies them.
    fn resolve(&self, mut scope: usize, mut atom: Atom) -> (usize, Atom) {
        while let Atom::Input(i) = atom
            && let Some(inputs) = &self.scopes[scope].inputs
        {
            (scope, atom) = inputs[usize::from(i)];
        }
        if matches!(atom, Word(_)) {
            scope = 0;
        }
        (scope, atom)
    }

    fn enter(&mut self, scope: usize, base: usize, args: &[Atom]) -> usize {
        let defaults = &self.functions[&base].defaults;
        let inputs = (0..defaults.len())
            .map(|i| match args.get(i) {
                Some(&atom) => self.resolve(scope, atom),
                None => (0, Word(defaults[i])),
            })
            .collect();
        self.scope(Scope {
            base,
            inputs: Some(inputs),
        })
    }

    fn call(&mut self, scope: usize, pc: usize) -> Option<usize> {
        let (base, args) = callee(self.function(scope), pc)?;
        let inner = self.component.get(&base) == self.component.get(&self.scopes[scope].base);
        if inner || !self.functions.contains_key(&base) {
            return None;
        }
        Some(self.enter(scope, base, args))
    }

    fn term(&mut self, scope: usize, atom: Atom) -> Id {
        let (scope, atom) = self.resolve(scope, atom);
        let f = self.function(scope);
        let node = match atom {
            Word(n) => Node::Word(n),
            Atom::Input(i) => Node::Input(i),
            Atom::Global { slot, at } => Node::Global { slot, at },
            Atom::Ref(id) => {
                let def = &f.defs[&id];
                if let Op::Phi(from) = &def.op
                    && from.iter().any(|&pc| f.retreats.contains(&(pc, def.pc)))
                {
                    Node::Loop { at: def.pc }
                } else {
                    Node::Apply {
                        op: def.op.clone(),
                        at: def.pc,
                        args: def.args.iter().map(|&a| self.term(scope, a)).collect(),
                    }
                }
            }
            Atom::Result(at) => {
                let source = f.effects.iter().find(|e| e.pc == at).unwrap();
                Node::Apply {
                    op: source.op.clone(),
                    at,
                    args: source.args.iter().map(|&a| self.term(scope, a)).collect(),
                }
            }
        };
        self.node(node)
    }

    /// The conditions for entering a block, optionally along one branch outcome.
    fn outcome(&mut self, scope: usize, block: usize, condition: Option<bool>) -> Id {
        let reached = self.block(scope, block);
        let Some(nonzero) = condition else {
            return reached;
        };
        let f = self.function(scope);
        let value = f.tests[f.blocks[&block].last().unwrap()].value;
        let taken = self.holds(scope, value, &BTreeSet::from([0]), !nonzero);
        self.join([reached, taken], true)
    }

    fn block(&mut self, scope: usize, block: usize) -> Id {
        if let Some(&id) = self.blocks.get(&(scope, block)) {
            return id;
        }
        let f = self.function(scope);
        let id = match f.control.get(&block) {
            None => self.truth(true),
            Some(parents) => {
                let parts = parents
                    .iter()
                    .map(|&(pc, nonzero)| self.outcome(scope, f.block(pc), Some(nonzero)))
                    .collect::<Vec<_>>();
                self.join(parts, false)
            }
        };
        self.blocks.insert((scope, block), id);
        id
    }

    /// Alternatives supplying a joined value or a call result.
    fn sources(&mut self, scope: usize, atom: Atom) -> Option<Vec<Source>> {
        let f = self.function(scope);
        match atom {
            Atom::Ref(id) => {
                let def = &f.defs[&id];
                let Op::Phi(from) = &def.op else { return None };
                if from
                    .iter()
                    .any(|&pc| pc < f.entry || f.retreats.contains(&(pc, def.pc)))
                {
                    return None;
                }
                Some(
                    from.iter()
                        .zip(&def.args)
                        .flat_map(|(&pc, &arg)| {
                            let block = f.block(pc);
                            control::edges(f, block)
                                .filter(|(_, e)| matches!(e, Edge::Pc(to) if *to == def.pc))
                                .map(move |(condition, _)| (scope, block, condition, arg))
                        })
                        .collect(),
                )
            }
            Atom::Result(pc) => {
                let inner = self.call(scope, pc)?;
                let g = self.function(inner);
                Some(
                    g.blocks
                        .keys()
                        .flat_map(|&block| {
                            control::edges(g, block).filter_map(move |(condition, edge)| {
                                let Edge::Return(v) = edge else { return None };
                                Some((inner, block, condition, *v))
                            })
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }

    /// Whether membership of the value in the word set equals `member`.
    fn holds(&mut self, scope: usize, atom: Atom, words: &BTreeSet<u16>, member: bool) -> Id {
        let (scope, atom) = self.resolve(scope, atom);
        if let Word(n) = atom {
            return self.truth(words.contains(&n) == member);
        }
        let key = (scope, atom, words.clone(), member);
        if let Some(&id) = self.queries.get(&key) {
            return id;
        }
        let id = if let Some(sources) = self.sources(scope, atom) {
            let parts = sources
                .into_iter()
                .map(|(at, block, condition, value)| {
                    let selected = self.outcome(at, block, condition);
                    let value = self.holds(at, value, words, member);
                    self.join([selected, value], true)
                })
                .collect::<Vec<_>>();
            self.join(parts, false)
        } else {
            self.leaf(scope, atom, words, member)
        };
        self.queries.insert(key, id);
        id
    }

    fn leaf(&mut self, scope: usize, atom: Atom, words: &BTreeSet<u16>, member: bool) -> Id {
        if let Atom::Ref(id) = atom {
            let def = &self.function(scope).defs[&id];
            if def.op.is_predicate() {
                let allowed = [0, 1].map(|n| words.contains(&n) == member);
                if allowed[0] == allowed[1] {
                    return self.truth(allowed[0]);
                }
                let nonzero = allowed[1];
                let (value, rest) = match (&def.op, def.args.as_slice()) {
                    (Op::Zero, &[value]) => (value, vec![Word(0)]),
                    (Op::EqAny, &[literal @ Word(_), value]) => (value, vec![literal]),
                    (Op::EqAny, [value, rest @ ..]) => (*value, rest.to_vec()),
                    _ => (atom, vec![]),
                };
                let literals = rest
                    .iter()
                    .map(|&v| match self.resolve(scope, v).1 {
                        Word(n) => Some(n),
                        _ => None,
                    })
                    .collect::<Option<BTreeSet<_>>>();
                if let Some(set) = literals
                    && !set.is_empty()
                {
                    return self.holds(scope, value, &set, nonzero);
                }
                let term = self.term(scope, atom);
                return self.test(term, nonzero);
            }
        }
        let term = self.term(scope, atom);
        if words.len() == 1 && words.contains(&0) {
            return self.test(term, !member);
        }
        let mut args = vec![term];
        args.extend(words.iter().map(|&n| self.node(Node::Word(n))));
        let at = match atom {
            Atom::Global { at, .. } | Atom::Result(at) => at,
            Atom::Ref(id) => self.function(scope).defs[&id].pc,
            _ => 0,
        };
        let equal = self.node(Node::Apply {
            op: Op::EqAny,
            at,
            args,
        });
        self.test(equal, member)
    }

    /// Conditions for one edge between blocks, leaving the inputs free.
    pub fn edge(&mut self, base: usize, block: usize, condition: Option<bool>) -> Id {
        let scope = self.scope(Scope { base, inputs: None });
        self.outcome(scope, block, condition)
    }

    pub fn get(&self, id: Id) -> &Node {
        &self.nodes[id]
    }

    /// Conditions within the routine, leaving its inputs free.
    pub fn local(&mut self, base: usize, pc: usize) -> Id {
        let scope = self.scope(Scope { base, inputs: None });
        self.block(scope, self.function(scope).block(pc))
    }

    /// Conditions through one direct call, binding the inputs to its arguments.
    pub fn through(&mut self, caller: usize, call: usize, pc: usize) -> Option<Id> {
        let outer = self.scope(Scope {
            base: caller,
            inputs: None,
        });
        let inner = self.call(outer, call)?;
        let reached = self.block(outer, self.function(outer).block(call));
        let body = self.block(inner, self.function(inner).block(pc));
        Some(self.join([reached, body], true))
    }

    pub fn size(&self) -> usize {
        self.nodes.len()
    }

    /// Whether some branch on the way offers alternatives.
    pub fn alternatives(&self, id: Id) -> bool {
        self.export(vec![id])
            .values()
            .any(|n| matches!(n, Node::Any(ids) if ids.len() > 1))
    }

    /// The nodes needed to read the given formulas.
    pub fn export(&self, mut pending: Vec<Id>) -> BTreeMap<Id, &Node> {
        let mut nodes = BTreeMap::new();
        while let Some(id) = pending.pop() {
            let node = &self.nodes[id];
            if nodes.insert(id, node).is_none() {
                match node {
                    Node::Apply { args, .. } => pending.extend(args),
                    Node::All(ids) | Node::Any(ids) => pending.extend(ids),
                    Node::Test { value, .. } => pending.push(*value),
                    _ => {}
                }
            }
        }
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, machine};
    use anyhow::Result;

    fn story(routines: &[&[u8]]) -> (Vm, Vec<u8>, Vec<usize>) {
        let mut story = std::fs::read("target/timed.z3").unwrap();
        let mut bases = Vec::new();
        for code in routines {
            story.resize(story.len().next_multiple_of(2), 0);
            bases.push(story.len());
            let packed = |i: usize| ((bases[i] / 2) as u16).to_be_bytes();
            let mut code = code.to_vec();
            // A call to 0xff, i stands for the packed address of an earlier routine.
            for at in 0..code.len() - 1 {
                if code[at] == 0xff {
                    let address = packed(code[at + 1].into());
                    code[at..at + 2].copy_from_slice(&address);
                }
            }
            story.extend(code);
        }
        (machine(&story, 1), story, bases)
    }

    fn show(c: &Conditions, id: Id) -> String {
        let list = |ids: &[Id], sep: &str| {
            ids.iter()
                .map(|&i| show(c, i))
                .collect::<Vec<_>>()
                .join(sep)
        };
        match &c.nodes[id] {
            Node::Word(n) => n.to_string(),
            Node::Input(i) => format!("i{i}"),
            Node::Global { slot, .. } => format!("g{slot}"),
            Node::Apply { op, args, .. } => format!("{op:?}({})", list(args, ",")),
            Node::Loop { .. } => "loop".into(),
            Node::Test { value, nonzero } => {
                format!("{}{}", if *nonzero { "" } else { "!" }, show(c, *value))
            }
            Node::All(ids) if ids.is_empty() => "true".into(),
            Node::Any(ids) if ids.is_empty() => "false".into(),
            Node::All(ids) => format!("({})", list(ids, " & ")),
            Node::Any(ids) => format!("({})", list(ids, " | ")),
        }
    }

    fn lift(vm: &Vm, story: &[u8], roots: &[usize]) -> Result<Program> {
        let (functions, opaque) =
            super::super::program(vm, story, roots, &Default::default(), false)?;
        assert!(opaque.is_empty(), "{opaque:?}");
        Ok(functions)
    }

    #[test]
    fn either_input_reaches_the_write() -> Result<()> {
        // jz i0 ?~write; jz i1 ?rtrue; write: store g0 1; rtrue
        let code = [
            2, 0, 0, 0, 0, 0xa0, 1, 0x45, 0xa0, 2, 0xc1, 0x0d, 16, 1, 0xb0,
        ];
        let (vm, story, bases) = story(&[&code]);
        let functions = lift(&vm, &story, &bases)?;
        let f = &functions[&bases[0]];
        let pc = f.effects[0].pc;
        assert!(!f.guards.contains_key(&pc));
        assert_eq!(f.control[&f.block(pc)].len(), 2);
        let mut c = Conditions::new(&functions);
        let id = c.local(bases[0], pc);
        assert_eq!(show(&c, id), "(i0 | i1)");
        assert!(c.alternatives(id));
        let none = BTreeMap::new();
        assert!(!control::admits(f, f.block(pc), &none));
        let test = f.entry;
        assert!(control::admits(
            f,
            f.block(pc),
            &BTreeMap::from([(test, false)])
        ));
        assert!(!control::admits(
            f,
            f.block(pc),
            &BTreeMap::from([(test, true)])
        ));
        Ok(())
    }

    #[test]
    fn arguments_and_results_cross_calls() -> Result<()> {
        // Returns true when its input is 7 or global 3 is set.
        let helper = [1, 0, 0, 0x41, 1, 7, 0xc1, 0xa0, 19, 0xc0, 0xb0];
        // Calls the helper with its own input and writes when the result is true.
        let middle = [
            1, 0, 0, 0xe0, 0x2f, 0xff, 0, 1, 0, 0xa0, 0, 0xc0, 0x0d, 16, 1, 0xb0,
        ];
        let root = |n| [0, 0xe0, 0x1f, 0xff, 1, n, 0, 0xb8];
        let (vm, story, bases) = story(&[&helper, &middle, &root(7), &root(8)]);
        let functions = lift(&vm, &story, &bases)?;
        let write = functions[&bases[1]].effects.last().unwrap().pc;
        let mut c = Conditions::new(&functions);
        let id = c.local(bases[1], write);
        assert_eq!(show(&c, id), "(EqAny(i0,7) | g3)");
        for (root, want) in [(bases[2], "true"), (bases[3], "g3")] {
            let id = c.through(root, functions[&root].entry, write).unwrap();
            assert_eq!(show(&c, id), want);
        }
        assert!(c.size() > 4);
        Ok(())
    }

    #[test]
    fn loops_and_recursion_stay_symbolic() -> Result<()> {
        // dec_chk i0 0 ?rtrue; store g0 1; jump back.
        let code = [1, 0, 0, 0x04, 1, 0, 0xc1, 0x0d, 16, 1, 0x8c, 0xff, 0xf7];
        let mut code = code.to_vec();
        code[11..13].copy_from_slice(&(-8i16).to_be_bytes());
        let mut story = std::fs::read("target/timed.z3")?;
        let base = story.len();
        story.extend(&code);
        let vm = machine(&story, 1);
        let functions = lift(&vm, &story, &[base])?;
        let f = &functions[&base];
        assert_eq!(f.retreats.len(), 1);
        let mut c = Conditions::new(&functions);
        let id = c.local(base, f.effects[0].pc);
        assert_eq!(show(&c, id), "!SignedLt(Sub(loop,1),0)");

        story.resize(story.len().next_multiple_of(2), 0);
        let base = story.len();
        let [hi, lo] = ((base / 2) as u16).to_be_bytes();
        story.extend([
            0, 0xe0, 0x3f, hi, lo, 0, 0xa0, 0, 0xc1, 0x0d, 16, 1, 0xab, 17,
        ]);
        let vm = machine(&story, 1);
        let functions = lift(&vm, &story, &[base])?;
        let mut c = Conditions::new(&functions);
        let id = c.local(base, functions[&base].effects.last().unwrap().pc);
        assert!(show(&c, id).starts_with("Call("), "{}", show(&c, id));
        assert!(c.through(base, functions[&base].entry, base + 9).is_none());
        Ok(())
    }

    #[test]
    fn dominating_guards_are_implied() -> Result<()> {
        for name in ["zork1", "planetfall", "suspended"] {
            let story = std::fs::read(format!("target/{name}.z3"))?;
            let vm = machine(&story, 1);
            let tables = crate::syntax::parse(&story, vm.entries())?;
            let roots = tables.actions.iter().copied().filter(|&r| r != 0);
            let functions = lift(&vm, &story, &roots.collect::<Vec<_>>())?;
            for f in functions.values() {
                for (&pc, guards) in &f.guards {
                    for &(test, nonzero) in guards {
                        // Removing one necessary outcome must close every path.
                        let outcomes = |skip| {
                            let mut pending = vec![f.block(pc)];
                            let mut seen = BTreeSet::new();
                            while let Some(block) = pending.pop() {
                                let Some(parents) = f.control.get(&block) else {
                                    return true;
                                };
                                for &p in parents {
                                    if Some(p) != skip && seen.insert(p) {
                                        pending.push(f.block(p.0));
                                    }
                                }
                            }
                            false
                        };
                        assert!(outcomes(None));
                        assert!(!outcomes(Some((test, nonzero))), "{name} {pc:#x} {test:#x}");
                    }
                }
            }
        }
        Ok(())
    }
}

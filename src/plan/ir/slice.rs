//! Regress requested writes through calls, object-property dispatch and syntax.
use super::{
    Code, Leaf, Rule, Vm, facts, globals, goal, guards, handlers, literal, objects, role, rows,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

mod contexts;
mod symbolic;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Term {
    Constant(u64),
    Variable(u64),
}
use Term::{Constant, Variable};

fn term(site: &Value, i: usize) -> Option<Term> {
    if let Some(v) = literal(&site["operands"][i]) {
        return Some(Constant(v));
    }
    let [origin] = rows(&site["origins"][i]) else {
        return None;
    };
    origin["constant"].as_u64().map(Constant).or_else(|| {
        origin["variable"]
            .as_u64()
            .filter(|v| *v != 0)
            .map(Variable)
    })
}

// A sibling traversal has the same owner as its child seed, including loop-carried values.
pub(super) fn owner(body: &[Value], test: &Value) -> Option<u64> {
    let mut pending = vec![test];
    let mut seen = BTreeSet::new();
    let mut parents = BTreeSet::new();
    while let Some(site) = pending.pop() {
        let origins = rows(&site["origins"][0]);
        if origins.is_empty() {
            return None;
        }
        for origin in origins {
            let pc = origin["result"].as_u64()?;
            if !seen.insert(pc) {
                continue;
            }
            let read = body.iter().find(|s| s["pc"] == pc)?;
            match read["op"].as_str()? {
                "get_child" => {
                    parents.insert(literal(&read["operands"][0])?);
                }
                "get_sibling" => pending.push(read),
                _ => return None,
            }
        }
    }
    (parents.len() == 1).then(|| parents.pop_first().unwrap())
}

#[derive(Clone, Default, Eq, Ord, PartialEq, PartialOrd)]
struct Path {
    bound: BTreeMap<u64, u64>,
    flags: BTreeSet<(Term, u64, bool)>,
    tests: BTreeSet<(u64, bool, Vec<u64>)>,
    requires: BTreeSet<String>,
}

impl Path {
    fn bind(&mut self, source: Term, value: u64) -> bool {
        match source {
            Constant(n) => n == value,
            Variable(v) => *self.bound.entry(v).or_insert(value) == value,
        }
    }

    fn conditions(&mut self, code: &Code, frame: &contexts::Frame, site: &Value) -> bool {
        let body = frame.body;
        self.requires.extend(facts::requirements(code, body, site));
        for (test, when) in guards(body, site) {
            if test["op"] == "test_attr"
                && let Some(source @ Variable(_)) = term(test, 0)
                && let Some(bit) = literal(&test["operands"][1])
            {
                self.flags.insert((source, bit, when));
            }
            let values = match test["op"].as_str() {
                Some("jz") => vec![0],
                Some("je") => {
                    let Some(v) = rows(&test["operands"])
                        .iter()
                        .skip(1)
                        .map(literal)
                        .collect::<Option<Vec<_>>>()
                    else {
                        continue;
                    };
                    v
                }
                _ => continue,
            };
            match term(test, 0) {
                Some(Constant(n)) if values.contains(&n) != when => return false,
                Some(Variable(v))
                    if v < 16
                        || ["action", "direct", "indirect", "actor"]
                            .iter()
                            .any(|k| role(code.dispatcher, k) == Some(v)) =>
                {
                    self.tests.insert((v, when, values));
                }
                None if when && values.len() == 1 => {
                    if test["op"] != "je" {
                        continue;
                    }
                    if let Some((slot, delta)) = symbolic::adjustment(body, test) {
                        let before = (values[0] as i16).wrapping_sub(delta);
                        self.requires.insert(format!("global:{slot}={before}"));
                        continue;
                    }
                    let Some(p) = symbolic::parent(frame, test).or_else(|| owner(body, test))
                    else {
                        return false;
                    };
                    if p != 0 && values[0] != 0 {
                        self.requires.insert(format!("in=#{}:#{p}", values[0]));
                    }
                }
                _ => {}
            }
        }
        self.compatible()
    }

    fn compatible(&self) -> bool {
        self.tests
            .iter()
            .all(|(v, w, ns)| self.bound.get(v).is_none_or(|n| ns.contains(n) == *w))
    }

    fn caller(&self, edge: &Edge) -> Option<Self> {
        let mut next = Self {
            requires: self.requires.clone(),
            ..Self::default()
        };
        let actual = |v: u64| {
            if v >= 16 {
                Some(Variable(v))
            } else {
                edge.context_site["operands"][v as usize]
                    .as_u64()
                    .map(Constant)
                    .or_else(|| term(edge.site, v as usize))
            }
        };
        for &(source, bit, when) in &self.flags {
            let object = match source {
                Constant(_) => source,
                Variable(v) => actual(v)?,
            };
            next.flags.insert((object, bit, when));
        }
        for (&v, &n) in &self.bound {
            if !next.bind(actual(v)?, n) {
                return None;
            }
        }
        if let Some((source, id)) = edge.receiver
            && !next.bind(source, id)
        {
            return None;
        }
        for (v, w, ns) in &self.tests {
            match actual(*v) {
                Some(Constant(n)) if ns.contains(&n) != *w => return None,
                Some(Variable(t)) => {
                    next.tests.insert((t, *w, ns.clone()));
                }
                None => {
                    let origins = rows(&edge.site["origins"][*v as usize]);
                    if origins.is_empty()
                        || origins.iter().all(|o| {
                            o["constant"]
                                .as_u64()
                                .is_some_and(|n| ns.contains(&n) != *w)
                        })
                    {
                        return None;
                    }
                }
                _ => {}
            }
        }
        Some(next)
    }
}

struct Edge<'a> {
    caller: u64,
    context_site: &'a Value,
    site: &'a Value,
    receiver: Option<(Term, u64)>,
}
type Write<'a> = (u64, &'a Value, Term);
#[derive(Default)]
struct Index<'a> {
    inventory: bool,
    rooms: BTreeSet<u64>,
    frames: HashMap<u64, contexts::Frame<'a>>,
    handlers: HashMap<u64, Vec<&'a Value>>,
    actions: HashMap<u64, Vec<&'a Value>>,
    nouns: HashMap<u64, String>,
    callers: HashMap<u64, Vec<Edge<'a>>>,
    receivers: HashMap<u64, Vec<(u64, u64)>>,
    writes: BTreeMap<Leaf, Vec<(u64, &'a Value)>>,
    flags: BTreeMap<(u64, bool), Vec<Write<'a>>>,
    destinations: BTreeMap<u64, Vec<Write<'a>>>,
    adjustments: BTreeMap<u8, Vec<(u64, &'a Value, i16)>>,
    transfers: BTreeMap<u64, Vec<Write<'a>>>,
}

impl<'a> Index<'a> {
    fn record(&mut self, code: &Code, vm: &Vm, r: u64, ins: &'a Value, site: &'a Value) {
        let operand = |i: usize| {
            site["operands"][i]
                .as_u64()
                .map(Constant)
                .or_else(|| term(ins, i))
        };
        if ins["op"] == "insert_obj" || ins["op"] == "remove_obj" {
            self.moves(r, ins, site, operand);
            return;
        }
        if let (Some(source), Some(Constant(n)), Some(op @ ("set_attr" | "clear_attr"))) =
            (operand(0), operand(1), ins["op"].as_str())
        {
            self.flags
                .entry((n, op == "set_attr"))
                .or_default()
                .push((r, site, source));
        }
        for e in rows(&ins["effects"]) {
            if let Some((slot, delta)) = symbolic::step(e) {
                self.adjustments
                    .entry(slot)
                    .or_default()
                    .push((r, site, delta));
            }
            let keys: &[&str] = match e["kind"].as_str() {
                Some("variable") => &["variable", "value"],
                Some("property") if !e["value"].is_null() => &["object", "property", "value"],
                _ => continue,
            };
            let mut resolved = e.clone();
            for (i, &key) in keys.iter().enumerate() {
                if let Some(Constant(n)) = operand(i) {
                    resolved[key] = serde_json::json!({"large":n});
                }
            }
            let effect = if e["kind"] == "variable" {
                globals::store(&resolved, code.dispatcher)
            } else {
                facts::effect(&resolved)
            };
            if let Some(s) = effect
                && let Ok(goal::Test::Leaf(l, _)) = goal::Test::atom(&s, vm.game.story(), vm)
            {
                self.writes.entry(l).or_default().push((r, site));
            }
        }
    }
}

fn ground(
    index: &Index,
    code: &Code,
    vm: &Vm,
    path: &Path,
    row: &Value,
    effect: &str,
    out: &mut Vec<Rule>,
) {
    let (Some(action), Some(actor), Some(direct)) = (
        role(code.dispatcher, "action"),
        role(code.dispatcher, "actor"),
        role(code.dispatcher, "direct"),
    ) else {
        return;
    };
    let Some(verb) = row["action"].as_u64() else {
        return;
    };
    let who = goal::global(vm.memory(), (actor - 16) as u8) as u16;
    if !(1..=vm.game.objects()).contains(&who) {
        return;
    }
    let mut bound = path.clone();
    if !bound.bind(Variable(action), verb) || !bound.bind(Variable(actor), who.into()) {
        return;
    }
    let slots = rows(&row["slots"]);
    if row["arity"] != slots.len() || slots.len() > 2 {
        return;
    }
    if !bound.compatible()
        || bound.bound.iter().any(|(&v, &n)| v < 16 && n != 0)
        || bound
            .tests
            .iter()
            .any(|(v, w, ns)| *v < 16 && ns.contains(&0) != *w)
    {
        return;
    }
    let indirect = role(code.dispatcher, "indirect");
    let mut args = vec![(bound, Vec::<String>::new())];
    for (i, var) in [Some(direct), indirect].into_iter().enumerate() {
        let Some(var) = var else {
            if i < slots.len() {
                return;
            }
            break;
        };
        let mut candidates = vec![];
        for (mut state, words) in args {
            let Some(slot) = slots.get(i) else {
                if state.bind(Variable(var), 0) && state.compatible() {
                    candidates.push((state, words));
                }
                continue;
            };
            let class = slot["find"].as_u64().filter(|&n| n < 32);
            let values = if let Some(&n) = state.bound.get(&var) {
                vec![n]
            } else if let Some((_, _, ids)) = state.tests.iter().find(|(v, w, _)| *v == var && *w) {
                ids.clone()
            } else if i == 1 && class.is_some() {
                (1..=vm.game.objects()).map(u64::from).collect()
            } else {
                continue;
            };
            for n in values {
                if n == 0
                    || n > u64::from(vm.game.objects())
                    || class.is_some_and(|b| !objects::flag(vm.memory(), n as u16, b as u8))
                {
                    continue;
                }
                let mut branch = state.clone();
                if !branch.bind(Variable(var), n) || !branch.compatible() {
                    continue;
                }
                let Some(noun) = index.nouns.get(&n) else {
                    continue;
                };
                let flags = rows(&slot["search_flags"]);
                let mut names = words.clone();
                names.push(noun.clone());
                let held = flags.iter().any(|v| {
                    *v == "HAVE" || *v == "HELD" && !flags.iter().any(|f| *f == "ON-GROUND")
                });
                if index.inventory
                    && !held
                    && n != u64::from(who)
                    && (slot["search_mask"] == 0
                        || flags
                            .iter()
                            .any(|v| *v == "CARRIED" || *v == "HELD" || *v == "TAKE"))
                {
                    let mut carried = branch.clone();
                    carried.requires.insert(format!("in=#{n}:#{who}"));
                    candidates.push((carried, names.clone()));
                }
                branch.requires.insert(if held {
                    format!("in=#{n}:#{who}")
                } else {
                    format!("here=#{n}")
                });
                candidates.push((branch, names));
            }
        }
        args = candidates;
    }
    'binding: for (mut state, words) in args {
        for (&v, &n) in &state.bound {
            if v >= 16 && ![action, actor, direct].contains(&v) && Some(v) != indirect {
                state
                    .requires
                    .insert(format!("global:{}={}", v - 16, n as i16));
            }
        }
        for &(source, bit, when) in &state.flags {
            let id = match source {
                Constant(id) => id,
                Variable(v) => match state.bound.get(&v) {
                    Some(&id) => id,
                    None => continue 'binding,
                },
            };
            if id == 0 || id > vm.game.objects().into() || bit >= 32 {
                continue 'binding;
            }
            state.requires.insert(super::flag(id, bit, when));
        }
        if !state.compatible() || state.requires.contains(effect) {
            continue;
        }
        if let Some(command) = handlers::commands(
            row,
            words.first().map_or("", String::as_str),
            words.get(1).map(String::as_str),
        )
        .into_iter()
        .next()
        {
            out.push(Rule {
                command,
                requires: state.requires.into_iter().collect(),
                effects: vec![effect.to_owned()],
            });
        }
    }
}

impl<'a> Index<'a> {
    fn writers(&self, code: &Code, vm: &Vm, fact: &Leaf, out: &mut Vec<Rule>) {
        let mut pending = vec![];
        let mut bind = |item: u16, sites: &[Write<'a>]| {
            for &(r, site, source) in sites {
                let mut path = Path::default();
                if source == Variable(16)
                    && !self.rooms.is_empty()
                    && !self.rooms.contains(&u64::from(item))
                {
                    continue;
                }
                if path.bind(source, item.into()) {
                    pending.push((r, site, path, Vec::new()));
                }
            }
        };
        let effect = match *fact {
            Leaf::Parent(item, p) => {
                if let Some(sites) = self.transfers.get(&p.into()) {
                    bind(item, sites);
                }
                if p == 0 {
                    format!("out=#{item}")
                } else {
                    if let Some(sites) = self.destinations.get(&item.into()) {
                        bind(p, sites);
                    }
                    format!("in=#{item}:#{p}")
                }
            }
            Leaf::Flag(id, b, w) => {
                if let Some(sites) = self.flags.get(&(b.into(), w)) {
                    bind(id, sites);
                }
                super::flag(id.into(), b.into(), w)
            }
            Leaf::Global(v, goal::Compare::Eq, n) => {
                let initial = goal::global(vm.memory(), v);
                for &(r, site, delta) in self.adjustments.get(&v).into_iter().flatten() {
                    if n.cmp(&initial) == delta.cmp(&0) {
                        let mut path = Path::default();
                        path.requires
                            .insert(format!("global:{v}={}", n.wrapping_sub(delta)));
                        pending.push((r, site, path, Vec::new()));
                    }
                }
                format!("global:{v}={n}")
            }
            Leaf::Property(id, p, goal::Compare::Eq, n) => format!("property:#{id}:{p}={n}"),
            _ => return,
        };
        for &(r, site) in self.writes.get(fact).into_iter().flatten() {
            pending.push((r, site, Path::default(), Vec::new()));
        }
        let mut seen = BTreeSet::new();

        while let Some((r, site, mut path, mut chain)) = pending.pop() {
            let frame = &self.frames[&r];
            if !path.conditions(code, frame, site)
                || !frame.specialize(&mut path)
                || !seen.insert((r, path.clone()))
            {
                continue;
            }
            for row in self.handlers.get(&r).into_iter().flatten() {
                ground(self, code, vm, &path, row, &effect, out);
            }
            if let Some(action) = role(code.dispatcher, "action")
                && let Some((_, _, verbs)) = path.tests.iter().find(|(v, w, _)| *v == action && *w)
            {
                for &(v, n) in self.receivers.get(&r).into_iter().flatten() {
                    let mut branch = path.clone();
                    if v == 16 || role(code.dispatcher, "room") == Some(v) {
                        branch.requires.insert(format!("global:{}={n}", v - 16));
                    }
                    if branch.bind(Variable(v), n) && branch.compatible() {
                        for row in verbs.iter().filter_map(|v| self.actions.get(v)).flatten() {
                            ground(self, code, vm, &branch, row, &effect, out);
                        }
                    }
                }
            }
            chain.push(r);
            for edge in self.callers.get(&r).into_iter().flatten() {
                if !chain.contains(&edge.caller)
                    && let Some(caller) = path.caller(edge)
                {
                    pending.push((edge.caller, edge.context_site, caller, chain.clone()));
                }
            }
        }
    }
}

pub(super) fn regress(
    code: &Code,
    vm: &Vm,
    goals: &BTreeSet<Leaf>,
    blocked: &BTreeSet<u64>,
    inventory: bool,
    out: &mut Vec<Rule>,
) {
    let Some(paths) = code.ir.get("effect_paths") else {
        return;
    };
    let mut index = Index::new(code, vm, paths, blocked);
    index.inventory = inventory;
    index.rooms = code.exit_rooms();
    let mut pending = goals.clone();
    let mut seen = BTreeSet::new();
    let mut derived = Vec::new();
    while let Some(fact) = pending.pop_first() {
        if !seen.insert(fact.clone()) {
            continue;
        }
        let offset = derived.len();
        index.writers(code, vm, &fact, &mut derived);
        for s in derived[offset..]
            .iter()
            .flat_map(|r| &r.requires)
            .collect::<BTreeSet<_>>()
        {
            if let Ok(goal::Test::Leaf(leaf, _)) = goal::Test::atom(s, vm.game.story(), vm) {
                pending.insert(leaf);
            }
        }
    }
    derived.sort_by(|a, b| {
        (&a.effects, &a.requires, &a.command).cmp(&(&b.effects, &b.requires, &b.command))
    });
    derived.dedup_by(|a, b| {
        a.command == b.command && a.requires == b.requires && a.effects == b.effects
    });
    if std::env::var_os("INVISISOLVER_TRACE").is_some() {
        for rule in &derived {
            eprintln!("slice {}", serde_json::to_string(rule).unwrap());
        }
    }
    out.extend(derived);
}

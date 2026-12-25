//! V3 handler semantics. All routine and instruction addresses are byte offsets.
mod calls;
mod condition;
mod control;
mod events;
pub(crate) use events::{Event, Tracker};
mod memory;
mod model;
mod query;
mod report;
pub(crate) use model::{Exit, Model};
pub(crate) use query::{Analysis, Destination, destinations};
#[cfg(test)]
mod dependencies;
mod ssa;
mod trace;
mod why;
mod world;

use crate::{Vm, machine, novelty::World, syntax};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ssa::{Edge, Function, Op, Value as Atom};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    time::Instant,
};

#[derive(Default, Serialize)]
struct Summary {
    calls: BTreeMap<usize, BTreeSet<usize>>,
    effects: BTreeSet<usize>,
    globals: BTreeSet<u8>,
    moves: BTreeSet<usize>,
    indirect: BTreeSet<usize>,
    unknown: BTreeSet<usize>,
    returns: BTreeSet<Atom>,
}

fn summary(f: &Function, targets: &Targets) -> Summary {
    let mut result = Summary::default();
    for expr in &f.effects {
        match expr.op {
            Op::Call => {
                let targets = if let Atom::Word(packed) = expr.args[0] {
                    (packed != 0)
                        .then_some(2 * usize::from(packed))
                        .into_iter()
                        .collect()
                } else {
                    if !targets.closed.contains(&expr.pc) {
                        result.unknown.insert(expr.pc);
                    }
                    result.indirect.insert(expr.pc);
                    targets.known.get(&expr.pc).cloned().unwrap_or_default()
                };
                result.calls.insert(expr.pc, targets);
            }
            Op::Opaque(_) => {
                result.unknown.insert(expr.pc);
            }
            Op::Output => {}
            _ => {
                result.effects.insert(expr.pc);
                match expr.op {
                    Op::Move | Op::Remove => {
                        result.moves.insert(expr.pc);
                    }
                    Op::StoreGlobal(slot) => {
                        result.globals.insert(slot);
                    }
                    Op::StoreVariable => {
                        result.unknown.insert(expr.pc);
                    }
                    _ => {}
                }
            }
        }
    }
    for edge in f.exits.values().chain(f.tests.values().map(|t| &t.taken)) {
        if let Edge::Return(v) = edge {
            result.returns.insert(*v);
        }
    }
    result
}

type Program = BTreeMap<usize, Function>;
pub(crate) type Calls = BTreeMap<usize, BTreeSet<usize>>;

/// Targets of indirect call sites. Closed sites have no others.
#[derive(Default)]
struct Targets {
    known: Calls,
    closed: BTreeSet<usize>,
}

fn bind(v: Atom, args: &[Atom], defaults: &[u16]) -> Atom {
    if let Atom::Input(i) = v {
        let index = usize::from(i);
        args.get(index)
            .copied()
            .unwrap_or_else(|| Atom::Word(defaults[index]))
    } else {
        v
    }
}

fn propagate(functions: &mut Program) {
    let mut resolved = BTreeSet::new();
    loop {
        let mut changes = BTreeMap::new();
        for (&base, f) in functions.iter() {
            for call in f
                .effects
                .iter()
                .filter(|e| e.op == Op::Call && !resolved.contains(&(base, e.pc)))
            {
                let Atom::Word(addr) = call.args[0] else {
                    continue;
                };
                let value = if addr == 0 {
                    Atom::Word(0)
                } else {
                    let Some(target) = functions.get(&(usize::from(addr) * 2)) else {
                        continue;
                    };
                    let mut returns = target
                        .exits
                        .values()
                        .chain(target.tests.values().map(|t| &t.taken))
                        .filter_map(|edge| match edge {
                            Edge::Return(v) => Some(*v),
                            _ => None,
                        });
                    let Some(v @ (Atom::Word(_) | Atom::Input(_))) = returns.next() else {
                        continue;
                    };
                    if !returns.all(|other| other == v)
                        || target.effects.iter().any(|e| matches!(e.op, Op::Opaque(_)))
                    {
                        continue;
                    }
                    bind(v, &call.args[1..], &target.defaults)
                };
                changes
                    .entry(base)
                    .or_insert_with(BTreeMap::new)
                    .insert(Atom::Result(call.pc), value);
            }
        }
        if changes.is_empty() {
            break;
        }
        for (base, aliases) in changes {
            for key in aliases.keys() {
                if let Atom::Result(pc) = key {
                    resolved.insert((base, *pc));
                }
            }
            functions.get_mut(&base).unwrap().simplify(aliases);
        }
    }
}

fn program(
    vm: &Vm,
    story: &[u8],
    roots: &[usize],
    targets: &Targets,
    verbose: bool,
) -> Result<(Program, BTreeMap<usize, String>)> {
    let mut functions = BTreeMap::new();

    let mut opaque = BTreeMap::new();
    let mut pending = roots.to_vec();
    let start = Instant::now();
    loop {
        while let Some(base) = pending.pop() {
            if functions.contains_key(&base) || opaque.contains_key(&base) {
                continue;
            }
            ensure!(
                base >= 64
                    && story
                        .get(base)
                        .is_some_and(|&n| n <= 15 && base + 1 + 2 * usize::from(n) < story.len()),
                "invalid routine at {base:#x}"
            );
            match Function::lift(vm, story, base) {
                Ok(function) => {
                    let s = summary(&function, targets);
                    pending.extend(s.calls.values().flatten().copied().filter(|&pc| pc != 0));

                    functions.insert(base, function);
                }
                Err(error) => {
                    opaque.insert(base, format!("{error:#}"));
                }
            }
            let done = functions.len() + opaque.len();
            if verbose && (done.is_power_of_two() || pending.is_empty()) {
                eprintln!(
                    "ir {done} routines, {} pending, {:.1} routines/s",
                    pending.len(),
                    done as f64 / start.elapsed().as_secs_f64()
                );
            }
        }
        propagate(&mut functions);
        for f in functions.values() {
            for e in &f.effects {
                if e.op == Op::Call
                    && let Atom::Word(addr) = e.args[0]
                {
                    let to = usize::from(addr) * 2;
                    if to != 0 && !functions.contains_key(&to) && !opaque.contains_key(&to) {
                        pending.push(to);
                    }
                }
            }
        }
        if pending.is_empty() {
            break;
        }
    }
    Ok((functions, opaque))
}

fn summarize(
    functions: &Program,
    opaque: &BTreeMap<usize, String>,
    targets: &Targets,
) -> BTreeMap<usize, Summary> {
    let mut summaries: BTreeMap<_, _> = functions
        .iter()
        .map(|(&base, f)| (base, summary(f, targets)))
        .collect();
    let mut callers = BTreeMap::<usize, BTreeSet<usize>>::new();
    for (&base, s) in &summaries {
        for targets in s.calls.values() {
            for &to in targets {
                callers.entry(to).or_default().insert(base);
            }
        }
    }
    for s in summaries.values_mut() {
        for (&pc, targets) in &s.calls {
            if targets.iter().any(|r| opaque.contains_key(r)) {
                s.unknown.insert(pc);
            }
        }
    }
    let mut queue: BTreeSet<_> = summaries.keys().copied().collect();
    while let Some(callee) = queue.pop_first() {
        let Some(parents) = callers.get(&callee) else {
            continue;
        };
        let (effects, unknown, globals, moves) = (
            summaries[&callee].effects.clone(),
            summaries[&callee].unknown.clone(),
            summaries[&callee].globals.clone(),
            summaries[&callee].moves.clone(),
        );
        for caller in parents {
            let s = summaries.get_mut(caller).unwrap();
            let size = s.effects.len() + s.unknown.len();
            s.effects.extend(&effects);
            s.unknown.extend(&unknown);
            s.globals.extend(&globals);
            s.moves.extend(&moves);
            if size < s.effects.len() + s.unknown.len() {
                queue.insert(*caller);
            }
        }
    }
    summaries
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Full,
    Stats,
    World,
    Explain(usize),
    Dot,
}

fn names(vm: &Vm, count: usize) -> BTreeMap<usize, String> {
    (1..=count)
        .map(|id| (id, vm.get_object_name(id as u16)))
        .collect()
}

/// Predicted targets of each call reached from the given routines.
pub(crate) fn call_targets(vm: &Vm, story: &[u8], roots: BTreeSet<usize>) -> Result<Calls> {
    let tables = syntax::parse(story, vm.entries()).ok();
    let layout = calls::Layout::new(vm, story, tables.as_ref());
    let (.., graph) = calls::close(vm, story, &layout, roots)?;
    let mut targets = Targets::default();
    graph.extend(&mut targets);
    Ok(targets.known)
}

fn analyze(
    vm: &Vm,
    story: &[u8],
    roots: &[usize],
    targets: &Targets,
    view: View,
    trace: &Value,
) -> Result<Value> {
    let (functions, opaque) = program(vm, story, roots, targets, true)?;
    match view {
        View::Explain(pc) => {
            return Ok(json!({"explanation":report::explain(&functions,pc,trace)?}));
        }
        View::Dot => return Ok(Value::String(report::dot(&functions, roots)?)),
        _ => {}
    }
    let summaries = summarize(&functions, &opaque, targets);
    let stats = report::coverage(&functions, opaque.len(), &summaries, trace);
    if view == View::Stats {
        return Ok(json!({"stats":stats,"opaque":opaque}));
    }
    let memory = functions
        .iter()
        .map(|(&base, f)| (base, memory::analyze(f)))
        .collect::<BTreeMap<_, _>>();
    let operators: BTreeMap<_, _> = roots
        .iter()
        .map(|&r| {
            (
                r,
                writers(&functions, r, true).into_iter().collect::<Vec<_>>(),
            )
        })
        .collect();
    let event_rules = functions
        .iter()
        .flat_map(|(base, f)| events::rules(*base, f))
        .collect::<Vec<_>>();
    let mut result = json!({"event_rules":event_rules,"stats":stats,"memory":memory,"operators":operators,"functions":functions,"summaries":summaries,"opaque":opaque});
    if let Ok(world) = World::read(story) {
        result["objects"] = json!(names(vm, world.objects.len() / 9));
    }
    Ok(result)
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let mut roots = BTreeSet::new();
    let mut path = None;
    let mut seed = 1;
    let mut handlers = false;
    let mut dispatch = false;
    let mut goal = None;
    let mut deep = false;
    let mut view = View::Full;
    for arg in args {
        if let Some(text) = arg.strip_prefix("--why=") {
            ensure!(view == View::Full, "choose only one IR view");
            view = View::World;
            goal = Some(text.to_owned());
            handlers = true;
            continue;
        }
        if arg == "--stats" || arg == "--world" || arg == "--dot" || arg.starts_with("--explain=") {
            ensure!(view == View::Full, "choose only one IR view");
            view = match arg.as_str() {
                "--stats" => View::Stats,
                "--world" => View::World,
                "--dot" => View::Dot,
                _ => View::Explain(usize::from_str_radix(
                    arg[10..].trim_start_matches("0x"),
                    16,
                )?),
            };
            continue;
        }
        if let Some(hex) = arg.strip_prefix("--routine=") {
            roots.insert(usize::from_str_radix(hex.trim_start_matches("0x"), 16)?);
        } else if let Some(p) = arg.strip_prefix("--trace=") {
            ensure!(path.replace(p).is_none(), "one trace file");
        } else if let Some(value) = arg.strip_prefix("--seed=") {
            seed = value.parse()?;
        } else if arg == "--deep" {
            deep = true;
        } else if arg == "--dispatch" {
            dispatch = true;
        } else if arg == "--handlers" {
            handlers = true;
        } else {
            anyhow::bail!("unknown IR option {arg}")
        }
    }
    ensure!(!deep || goal.is_some(), "--deep extends --why");
    ensure!(
        view != View::Dot || (!roots.is_empty() && !handlers && path.is_none()),
        "DOT requires explicit routines only"
    );
    let vm = machine(story, seed);
    let mut report = json!({"version":1,"story_sha256":crate::hex(Sha256::digest(story))});
    if handlers || roots.is_empty() && path.is_none() && !dispatch {
        let t = syntax::parse(story, vm.entries())?;
        roots.extend(
            t.actions
                .iter()
                .chain(&t.before)
                .copied()
                .filter(|&r| r != 0),
        );
        if view == View::Full {
            report["grammar"] = syntax::report(&t, vm.entries().len());
        }
    }
    let mut graph = None;
    if dispatch || view == View::World {
        let tables = syntax::parse(story, vm.entries()).ok();
        let layout = calls::Layout::new(&vm, story, tables.as_ref());
        let (functions, _, calls) = calls::close(&vm, story, &layout, roots.clone())?;
        roots.extend(calls::entry(story));
        roots.extend(calls.indirect());
        if view == View::World {
            let mut resolver = calls::Resolver::new(&functions, &layout, &calls);
            if let Some(goal) = &goal {
                let goal = why::Goal::parse(goal, &vm, layout.objects)?;
                report["objects"] = json!(names(&vm, layout.objects));
                report["why"] =
                    resolver.stable(|r| why::Graph::new(r, tables.as_ref()).explain(&goal, deep));
                println!("{report}");
                return Ok(());
            }
            let result = resolver.stable(|r| {
                let roles = world::Roles::new(&functions, r);
                world::World {
                    functions: &functions,
                    resolver: r,
                    tables: tables.as_ref(),
                    roles: &roles,
                }
                .report(&vm, story)
            });
            report["world"] = result;
            report["model"] = Model::new(&vm, story)?.report();
            println!("{report}");
            return Ok(());
        }
        graph = Some((calls, functions, layout));
    }
    let mut observed = BTreeMap::new();
    if let Some(path) = path {
        let commands = fs::read_to_string(path)?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect::<Vec<_>>();
        let trace = trace::collect(story, seed, &commands)?;
        let writes = trace.writes;
        observed = trace.calls;
        roots.extend(observed.values().flatten().copied());
        report["trace"] = trace.report;
        if let Some((graph, functions, layout)) = &graph {
            let checks = &mut report["trace"]["checks"];
            graph.check(&observed, checks);
            let mut resolver = calls::Resolver::new(functions, layout, graph);
            let ([closed, open], failures) = resolver.stable(|r| r.check(&writes));
            checks["writes"] = json!({"closed":closed,"open":open});
            checks["mismatches"]
                .as_array_mut()
                .unwrap()
                .extend(failures);
        }
    }

    let mut targets = Targets {
        known: observed,
        ..Targets::default()
    };
    if let Some((graph, ..)) = &graph {
        graph.extend(&mut targets);
    }
    let mut ir = analyze(
        &vm,
        story,
        &roots.into_iter().collect::<Vec<_>>(),
        &targets,
        view,
        &report["trace"],
    )?;
    if let Value::String(dot) = ir {
        print!("{dot}");
        return Ok(());
    }
    if let Some((graph, ..)) = &graph {
        report["calls"] = graph.report();
    }
    if view != View::Full {
        report.as_object_mut().unwrap().remove("trace");
    }
    report
        .as_object_mut()
        .unwrap()
        .append(ir.as_object_mut().unwrap());
    println!("{report}");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(crate) struct Writer {
    pub slot: u8,
    pub mask: u32,
    pub set: bool,
    pub guards: Vec<(u32, bool)>,
}

fn bit(value: Atom) -> Option<u32> {
    match value {
        Atom::Word(n @ 0..32) => Some(1 << (31 - n)),
        _ => None,
    }
}

fn attributes(f: &Function, pc: usize) -> impl Iterator<Item = (Atom, Atom, bool)> + '_ {
    f.guards
        .get(&pc)
        .into_iter()
        .flatten()
        .filter_map(|&(test, truth)| {
            let Atom::Ref(id) = f.tests.get(&test)?.value else {
                return None;
            };
            let expr = &f.defs[&id];
            (expr.op == Op::Attribute).then(|| (expr.args[0], expr.args[1], truth))
        })
}

fn writers(functions: &Program, base: usize, transitive: bool) -> BTreeSet<Writer> {
    let mut rules = BTreeSet::new();
    let mut pending = vec![(base, Vec::new(), Vec::new())];
    let mut seen = BTreeSet::new();
    while let Some((addr, args, path)) = pending.pop() {
        let Some(f) = functions.get(&addr) else {
            continue;
        };
        if !seen.insert((addr, args.clone(), path.clone())) {
            continue;
        }
        let resolve = |&v: &Atom| bind(v, &args, &f.defaults);
        for e in &f.effects {
            if !matches!(e.op, Op::SetAttribute | Op::ClearAttribute | Op::Call) {
                continue;
            }
            let mut conditions = path.clone();
            for (object, attr, truth) in attributes(f, e.pc) {
                if let Atom::Global { slot, .. } = resolve(&object)
                    && let Some(mask) = bit(resolve(&attr))
                {
                    conditions.push((slot, mask, truth));
                }
            }
            conditions.sort_unstable();
            conditions.dedup();
            if e.op == Op::Call {
                if transitive && let Atom::Word(target) = resolve(&e.args[0]) {
                    let params = e.args[1..].iter().map(resolve).collect();
                    pending.push((usize::from(target) * 2, params, conditions));
                }
            } else if let Atom::Global { slot, .. } = resolve(&e.args[0])
                && let Some(mask) = bit(resolve(&e.args[1]))
            {
                let guards = conditions
                    .into_iter()
                    .filter_map(|(v, m, b)| (v == slot).then_some((m, b)))
                    .collect();
                rules.insert(Writer {
                    slot,
                    mask,
                    set: e.op == Op::SetAttribute,
                    guards,
                });
            }
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarded_helper_and_return() -> Result<()> {
        let mut story = fs::read("target/timed.z3")?;
        let helper = story.len();
        let [hi, lo] = ((helper / 2) as u16).to_be_bytes();
        story.extend([2, 0, 0, 0, 3, 0x6b, 1, 2, 0xab, 1]);
        let base = story.len();
        story.extend([
            0, 0x4a, 16, 4, 0x40, 0xb2, 0x80, 0, 0xe0, 0x2f, hi, lo, 16, 0, 0xb8,
        ]);
        let vm = machine(&story, 1);
        let (functions, opaque) = program(&vm, &story, &[base], &Targets::default(), false)?;
        assert!(opaque.is_empty(), "{opaque:?}");
        let rules = writers(&functions, base, true);
        assert_eq!(
            rules,
            BTreeSet::from([Writer {
                slot: 0,
                mask: 1 << 28,
                set: true,
                guards: vec![(1 << 27, true)]
            }])
        );
        let root = &functions[&base];
        assert!(matches!(
            root.exits.values().last(),
            Some(Edge::Return(Atom::Global { slot: 0, .. }))
        ));
        let report = analyze(
            &vm,
            &story,
            &[base],
            &Targets::default(),
            View::Full,
            &Value::Null,
        )?;
        assert_eq!(
            report["summaries"][base.to_string()]["effects"],
            json!([helper + 5])
        );
        Ok(())
    }

    #[test]
    fn computed_variables() -> Result<()> {
        let lift = |code: &[u8]| -> Result<Function> {
            let mut story = fs::read("target/timed.z3")?;
            let base = story.len();
            story.extend([1, 0, 0]);
            story.extend(code);
            Function::lift(&machine(&story, 1), &story, base)
        };
        let returned = |f: &Function| match f.exits[&f.entry] {
            Edge::Return(v) => v,
            _ => unreachable!(),
        };
        let input = Atom::Input(0);
        let f = lift(&[0xae, 16, 0, 0xb8])?;
        let Atom::Ref(id) = returned(&f) else {
            panic!("expected a computed load")
        };
        let number = Atom::Global {
            slot: 0,
            at: f.entry,
        };
        assert_eq!(f.defs[&id].op, Op::Variable);
        assert_eq!(f.defs[&id].args, [number, input]);

        let f = lift(&[0x0d, 1, 17, 0xae, 1, 0, 0xb8])?;
        assert!(matches!(returned(&f), Atom::Global { slot: 1, .. }));

        let f = lift(&[0x4d, 16, 5, 0xab, 1])?;
        let Atom::Ref(id) = returned(&f) else {
            panic!("expected a conditional local")
        };
        assert_eq!(f.defs[&id].op, Op::Choose);
        assert_eq!(
            f.defs[&id].args,
            [number, Atom::Word(1), Atom::Word(5), input]
        );
        assert_eq!(f.effects[0].op, Op::StoreVariable);
        assert_eq!(f.effects[0].args, [number, Atom::Word(5)]);
        assert!(summary(&f, &Targets::default()).unknown.contains(&f.entry));

        // An empty return stops one path. The other keeps its effect.
        let f = lift(&[0xa0, 1, 0xc3, 0xb8, 0x0d, 16, 5, 0xb0])?;
        let ops = f.effects.iter().map(|e| &e.op).collect::<Vec<_>>();
        assert_eq!(ops, [&Op::Opaque("stack_underflow"), &Op::StoreGlobal(0)]);

        let f = lift(&[0xa5, 16, 0xab, 1])?;
        assert_eq!(f.effects[0].op, Op::StoreVariable);
        let f = lift(&[0x0d, 16, 1, 0x4d, 16, 5, 0xab, 1])?;
        assert_eq!(returned(&f), Atom::Word(5));
        assert_eq!(f.effects.len(), 1);
        Ok(())
    }

    #[test]
    fn walking_handlers_lift() -> Result<()> {
        for name in ["zork1", "zork2", "zork3", "planetfall", "suspended"] {
            let story = fs::read(format!("target/{name}.z3"))?;
            let vm = machine(&story, 1);
            let tables = syntax::parse(&story, vm.entries())?;
            let roots = tables
                .actions
                .iter()
                .chain(&tables.before)
                .copied()
                .filter(|&r| r != 0)
                .collect::<Vec<_>>();
            let (functions, opaque) = program(&vm, &story, &roots, &Targets::default(), false)?;
            assert!(opaque.is_empty(), "{name}: {opaque:?}");
            assert!(
                functions
                    .values()
                    .any(|f| { f.defs.values().any(|d| d.op == Op::Variable) })
            );
        }
        Ok(())
    }

    #[test]
    fn fold_global_and_prune_dead_path() -> Result<()> {
        let mut story = fs::read("target/timed.z3")?;
        let base = story.len();
        story.extend([0, 0x0d, 16, 0, 0xa0, 16, 0xc6, 0x0d, 17, 99, 0xb1, 0xb0]);
        let vm = machine(&story, 1);
        let f = Function::lift(&vm, &story, base)?;
        assert!(f.tests.is_empty());
        let s = summary(&f, &Targets::default());
        assert_eq!(s.globals, BTreeSet::from([0]));
        assert_eq!(s.returns, BTreeSet::from([Atom::Word(1)]));
        Ok(())
    }

    #[test]
    fn stack_join_and_wrap() -> Result<()> {
        let mut story = fs::read("target/timed.z3")?;
        let base = story.len();
        story.extend([
            1, 0, 0, 0xa0, 1, 0xc8, 0x15, 0, 1, 0, 0x9c, 5, 0xe8, 0x7f, 7, 0xb8,
        ]);
        let vm = machine(&story, 1);
        let f = Function::lift(&vm, &story, base)?;
        let phi = f
            .defs
            .values()
            .find(|e| matches!(e.op, Op::Phi(_)))
            .unwrap();
        assert_eq!(
            phi.args.iter().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([Atom::Word(65535), Atom::Word(7)])
        );
        Ok(())
    }
}

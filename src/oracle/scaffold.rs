//! Use oracle state predicates as planning targets. Replay decides every result.
use super::{Action, Gate, History, Model, Monitor, Predicate, Run, compare::complement, judge};
use crate::{
    goal::{self, Leaf, Spec, Test, View},
    plan::Index,
    vm::{State, Vm},
};
use anyhow::{Result, ensure};
use dezorkify::{Mask, Seen};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    time::Instant,
};

#[cfg(test)]
mod tests;

fn targets(test: &Predicate, neg: bool, out: &mut Vec<Leaf>) {
    match test {
        Predicate::All(items) | Predicate::Any(items) => {
            for t in items {
                targets(t, neg, out)
            }
        }
        Predicate::Not(t) => targets(t, !neg, out),
        Predicate::Within(a, b) if !neg => out.push(Leaf::Parent(*a, *b)),
        Predicate::Goal(Test::Leaf(l, _)) => match l {
            Leaf::Parent(_, 0) if neg => (),
            Leaf::Parent(o, _) if neg => out.push(Leaf::Parent(*o, 0)),
            Leaf::Flag(o, b, set) => out.push(Leaf::Flag(*o, *b, *set != neg)),
            Leaf::Global(s, op, n) if neg => out.push(Leaf::Global(*s, complement(*op), *n)),
            Leaf::Property(o, p, op, n) if neg => {
                out.push(Leaf::Property(*o, *p, complement(*op), *n))
            }
            Leaf::Death | Leaf::Pc(_) | Leaf::Text(_) | Leaf::Ended => (),
            _ if !neg => out.push(l.clone()),
            _ => (),
        },
        _ => (),
    }
}

impl Gate {
    fn possible(&self, live: &BTreeSet<&str>) -> bool {
        match self {
            Self::Id(id) => live.contains(id.as_str()),
            Self::All(v) => v.iter().all(|g| g.possible(live)),
            Self::Any { any } => any.iter().any(|g| g.possible(live)),
        }
    }

    fn needed<'a>(&'a self, h: &History, live: &BTreeSet<&str>, out: &mut BTreeSet<&'a str>) {
        if self.met(&h.times, usize::MAX) || !self.possible(live) {
            return;
        }
        match self {
            Self::Id(id) => {
                out.insert(id);
            }
            Self::All(v) | Self::Any { any: v } => {
                for g in v {
                    g.needed(h, live, out)
                }
            }
        }
    }
}

type Target<'a> = (&'a [Leaf], Option<&'a Leaf>);

struct Goals {
    steps: Vec<Vec<Leaf>>,
    targets: BTreeMap<(usize, usize), Vec<Leaf>>,
    win: Vec<Leaf>,
    responses: Vec<Vec<Leaf>>,
}
impl Goals {
    fn compile(m: &Monitor, h: &History) -> Self {
        let atoms = |p: &Predicate| {
            let mut out = vec![];
            targets(p, false, &mut out);
            out
        };
        Self {
            targets: m
                .machines
                .iter()
                .flat_map(|(&i, machine)| {
                    machine
                        .states
                        .iter()
                        .enumerate()
                        .filter_map(move |(j, s)| s.target.as_ref().map(|p| ((i, j), atoms(p))))
                })
                .collect(),
            steps: m.tests.iter().map(atoms).collect(),
            win: atoms(&m.win),
            responses: h.rules.iter().map(|r| atoms(&r.ensure)).collect(),
        }
    }

    fn ready<'a>(&'a self, m: &'a Monitor, h: &History) -> Option<Vec<Target<'a>>> {
        let mut live = BTreeSet::new();
        let mut result = vec![];
        for &i in &m.order {
            let step = &m.model.milestones[i];
            if m.model.version == 2 && !step.rising && h.early.contains_key(step.id.as_str()) {
                continue;
            }
            if step.after.as_ref().is_none_or(|g| g.possible(&live)) {
                live.insert(step.id.as_str());
            }
        }
        if !m.model.require.possible(&live) {
            return None;
        }
        for (i, r) in h.rules.iter().enumerate() {
            if r.start.is_some() {
                result.push((self.responses[i].as_slice(), None))
            }
        }
        let mut needed = BTreeSet::new();
        m.model.require.needed(h, &live, &mut needed);
        if needed.is_empty() {
            result.push((&self.win, None))
        }
        for &i in m.order.iter().rev() {
            let step = &m.model.milestones[i];
            if !needed.contains(step.id.as_str()) {
                continue;
            }
            if let Some(g) = &step.after
                && !g.met(&h.times, usize::MAX)
            {
                g.needed(h, &live, &mut needed);
            } else if let Some(Some(c)) = h.cursors.get(&i) {
                let target = self.targets.get(&(i, c.state)).unwrap_or(&self.steps[i]);
                result.push((target, m.machines[&i].states[c.state].via.as_ref()));
            } else {
                result.push((&self.steps[i], None));
            }
        }
        Some(result)
    }
}

struct Node<'a> {
    state: State,
    history: History<'a>,
    path: Vec<usize>,
}

type Priority = (bool, bool, usize, usize, bool, Reverse<usize>, usize);
type Signature<'a> = (
    usize,
    Vec<&'a str>,
    Vec<&'a str>,
    Vec<bool>,
    Vec<Option<usize>>,
    BTreeMap<usize, Option<super::machine::Cursor>>,
);
type Projection<'a> = (Vec<u8>, Vec<bool>, Vec<&'a str>, Vec<(usize, usize)>);
type Branch<'a> = (
    std::rc::Rc<Node<'a>>,
    std::collections::btree_set::IntoIter<usize>,
);

// Exact snapshots deduplicate branches with equivalent obligations. The smaller
// object and target projection affects priority only.
struct Frontier<'a> {
    pending: BTreeMap<Priority, VecDeque<Branch<'a>>>,
    seen: HashMap<Signature<'a>, Seen>,
    visited: HashSet<Projection<'a>>,
    facts: &'a BTreeSet<Leaf>,
    index: &'a Index,
    depth: usize,
}

impl<'a> Frontier<'a> {
    fn expand(
        &mut self,
        vm: &mut Vm,
        h: History<'a>,
        path: Vec<usize>,
        ready: Vec<Target>,
        random: bool,
    ) {
        let n = path.len();
        let left = self.depth - n;
        let index = self.index;
        let state = vm.state();
        let signature = (
            n,
            h.times.keys().copied().collect::<Vec<_>>(),
            h.early.keys().copied().collect::<Vec<_>>(),
            h.previous.clone(),
            h.rules.iter().map(|r| r.start).collect::<Vec<_>>(),
            h.cursors.clone(),
        );
        let table = self
            .seen
            .entry(signature)
            .or_insert_with(|| Seen::new(Mask::new(&[], false)));
        if !table.add(std::slice::from_ref(state.snapshot()))[0] {
            return;
        }
        let prep = index.preparations(vm, left);
        let distance = ready
            .iter()
            .filter_map(|(facts, _)| index.distance(vm, facts, left))
            .min()
            .unwrap_or_default();
        let mut commands: BTreeSet<_> = prep.iter().copied().collect();
        let mut repeat = false;
        for (facts, via) in ready {
            if !facts.is_empty() {
                let suggestions = index.suggestions(vm, facts, left, via);
                repeat |= random
                    && path.last().is_some_and(|&id| {
                        suggestions.contains(&id)
                            && facts.iter().any(|fact| index.retry(vm, id, fact))
                    });
                commands.extend(suggestions);
            }
        }
        if !commands.is_empty() {
            let mem = vm.memory();
            let view = View {
                vm,
                text: "",
                visited: &BTreeSet::new(),
                ended: false,
            };
            let world = (
                mem[crate::objects::entries(mem)].to_vec(),
                self.facts
                    .iter()
                    .map(|l| l.holds(&view))
                    .collect::<Vec<_>>(),
                h.times.keys().copied().collect::<Vec<_>>(),
                h.cursors
                    .iter()
                    .filter_map(|(&i, c)| c.map(|c| (i, c.state)))
                    .collect(),
            );
            let fresh = self.visited.insert(world);
            // Ordinary moves can advance the same queue while pursuing another goal.
            let (advance, work): (BTreeSet<_>, BTreeSet<_>) = commands
                .into_iter()
                .partition(|&id| index.advances_turns(id));
            let node = std::rc::Rc::new(Node {
                state,
                history: h,
                path,
            });
            let only_clock = work.is_empty();
            for (productive, candidates) in [(true, work), (only_clock, advance)] {
                if candidates.is_empty() {
                    continue;
                }
                let priority = (
                    productive,
                    fresh || repeat,
                    node.history.times.len(),
                    node.history.achieved.len(),
                    repeat,
                    Reverse(n + distance + usize::from(!prep.is_empty())),
                    n,
                );
                self.pending
                    .entry(priority)
                    .or_default()
                    .push_back((node.clone(), candidates.into_iter()));
            }
        }
    }
}

pub(crate) fn solve(
    story: &[u8],
    model: &str,
    oracle: &str,
    depth: usize,
    seed: u32,
    budget: usize,
    execute: bool,
) -> Result<Value> {
    let oracle: Model = serde_json::from_str(oracle)?;
    let mut vm = goal::boot(story, seed)?;
    let (mut monitor, mut history) = Monitor::new(&oracle, &vm)?;
    if !execute {
        monitor.machines.retain(|_, m| m.constraints_only());
        history
            .cursors
            .retain(|i, _| monitor.machines.contains_key(i));
    }
    let goals = Goals::compile(&monitor, &history);
    let facts = goals
        .steps
        .iter()
        .chain(&goals.responses)
        .chain(goals.targets.values())
        .flatten()
        .chain(&goals.win)
        .cloned()
        .collect();
    let spec = Spec::grounding(
        seed,
        &facts,
        match &monitor.never {
            Some(Predicate::Goal(t)) => Some(t.clone()),
            _ => None,
        },
    );
    let index = Index::ground(model, &mut Vm::new(&vm.game, seed), &spec)?;
    let trace = std::env::var_os("INVISISOLVER_TRACE").is_some();
    let mut frontier = Frontier {
        pending: BTreeMap::new(),
        seen: HashMap::new(),
        visited: HashSet::new(),
        facts: &facts,
        index: &index,
        depth,
    };
    let mut best = vec![];
    let mut score = (0, 0);
    let mut executed = 0;
    let mut pruned = 0;
    let mut won = false;
    let mut limited = false;
    let start = Instant::now();
    let mut next = Some((history, vec![]));
    loop {
        if let Some((mut h, path)) = next.take() {
            let turn = vm.run(&monitor.watch)?;
            let view = View {
                vm: &vm,
                text: &turn.text,
                visited: &turn.visited,
                ended: turn.ended,
            };
            let n = path.len();
            limited |= n == depth;
            monitor.observe(&mut h, &view, n, None);
            if trace {
                eprintln!(
                    "{}",
                    json!({"path":path.iter().map(|&i|&index.commands[i]).collect::<Vec<_>>(),"response":turn.text,"met":h.times})
                );
            }
            if h.failure.is_some() || goal::death_banner(&turn.text) {
                pruned += 1;
            } else if let Some(ready) = goals.ready(&monitor, &h) {
                won = oracle.require.met(&h.times, n + 1)
                    && h.rules.iter().all(|r| r.start.is_none())
                    && monitor.win.holds(&view);
                let progress = (h.times.len(), h.achieved.len());
                if won || progress > score {
                    score = progress;
                    best = path.clone();
                    eprintln!(
                        "scaffold {}/{} milestones, {} state targets, {executed}/{budget} commands, {:.1} commands/s",
                        score.0,
                        oracle.milestones.len(),
                        score.1,
                        executed as f64 / start.elapsed().as_secs_f64()
                    );
                }
                if won {
                    break;
                }
                if !turn.ended && !vm.asks_key() && n < depth && executed < budget {
                    frontier.expand(&mut vm, h, path, ready, turn.random);
                }
            } else {
                pruned += 1;
            }
        }
        if executed >= budget {
            break;
        }
        let Some(mut bucket) = frontier.pending.last_entry() else {
            break;
        };
        let (node, commands) = bucket.get_mut().front_mut().unwrap();
        if let Some(id) = commands.next() {
            vm.restore(&node.state);
            vm.line(&index.commands[id])?;
            executed += 1;
            let mut path = node.path.clone();
            path.push(id);
            next = Some((node.history.clone(), path));
        } else {
            bucket.get_mut().pop_front();
            if bucket.get().is_empty() {
                bucket.remove();
            }
        }
    }
    let inputs = best
        .into_iter()
        .map(|i| index.commands[i].clone())
        .collect::<Vec<_>>();
    let verdict = judge(
        story,
        &oracle,
        Run {
            seed,
            inputs: inputs.iter().cloned().map(Action::Line).collect(),
        },
    )?;
    ensure!(
        verdict["passed"] == won,
        "scaffold replay disagrees with search"
    );
    let blocked=(!won).then(||json!({"reason":if executed>=budget{"budget"}else if limited{"depth"}else{"frontier"},"ready":verdict["ready"],"waiting":verdict["blocked"]}));
    Ok(
        json!({"passed":won,"seed":seed,"inputs":inputs,"executed":executed,"pruned":pruned,"blocked":blocked,"verdict":verdict}),
    )
}

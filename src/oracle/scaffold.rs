//! Use oracle state predicates as planning targets. Replay decides every result.
use super::{Action, Gate, History, Model, Monitor, Predicate, Run, compare::complement, judge};
use crate::{
    goal::{self, Leaf, Spec, Test, View},
    plan::{Crossings, Index, Step},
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

pub(crate) mod audit;
mod schedule;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Scaffold,
    Execute,
    Causal,
    Destination,
}

pub(super) fn targets(test: &Predicate, neg: bool, out: &mut Vec<Leaf>) {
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
        self.matches(&|id, _| live.contains(id))
    }

    fn needed<'a>(
        &'a self,
        h: &History,
        live: &BTreeSet<&str>,
        current: bool,
        out: &mut BTreeSet<&'a str>,
    ) {
        let met = if current {
            self.current(h)
        } else {
            self.met(&h.times, usize::MAX)
        };
        if met || !self.possible(live) {
            return;
        }
        match self {
            Self::Id(id) | Self::Earlier { earlier: id } => {
                out.insert(id);
            }
            Self::All(v) | Self::Any { any: v } => {
                for g in v {
                    g.needed(h, live, current, out)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
enum Job {
    Step(usize),
    Response(usize),
    Win,
}

type Target<'a> = (&'a [Leaf], Option<&'a Leaf>);

struct Goals {
    steps: Vec<Vec<Leaf>>,
    preparation: Vec<Vec<Leaf>>,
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
            preparation: m
                .before
                .iter()
                .map(|p| p.as_ref().map_or_else(Vec::new, atoms))
                .collect(),
            win: atoms(&m.win),
            responses: h.rules.iter().map(|r| atoms(&r.ensure)).collect(),
        }
    }

    fn ground(
        &self,
        model: Value,
        vm: &Vm,
        monitor: &Monitor,
        seed: u32,
        inventory: bool,
    ) -> Result<(Index, BTreeSet<Leaf>)> {
        let facts = self
            .steps
            .iter()
            .chain(&self.preparation)
            .chain(&self.responses)
            .chain(self.targets.values())
            .flatten()
            .chain(&self.win)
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
        let index = Index::ground(model, &mut Vm::new(&vm.game, seed), &spec, inventory)?;
        Ok((index, facts))
    }

    fn preparing(&self, i: usize, h: &History) -> bool {
        !h.prepared[i]
            && !self.preparation[i].is_empty()
            && !matches!(h.cursors.get(&i),Some(Some(c)) if self.targets.contains_key(&(i,c.state)))
    }

    fn target<'a>(&'a self, job: Job, m: &'a Monitor, h: &History) -> Target<'a> {
        match job {
            Job::Step(i) if self.preparing(i, h) => (&self.preparation[i], None),
            Job::Step(i) => {
                if let Some(Some(c)) = h.cursors.get(&i) {
                    (
                        self.targets.get(&(i, c.state)).unwrap_or(&self.steps[i]),
                        m.machines[&i].states[c.state].via.as_ref(),
                    )
                } else {
                    (&self.steps[i], None)
                }
            }
            Job::Response(i) => (&self.responses[i], None),
            Job::Win => (&self.win, None),
        }
    }

    fn jobs(m: &Monitor, h: &History) -> Option<Vec<Job>> {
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
                result.push(Job::Response(i))
            }
        }
        let mut needed = BTreeSet::new();
        m.model.require.needed(h, &live, true, &mut needed);
        if needed.is_empty() {
            result.push(Job::Win)
        }
        for &i in m.order.iter().rev() {
            let step = &m.model.milestones[i];
            if !needed.contains(step.id.as_str()) {
                continue;
            }
            if let Some(g) = &step.after
                && !g.met(&h.times, usize::MAX)
            {
                g.needed(h, &live, false, &mut needed);
            } else {
                result.push(Job::Step(i));
            }
        }
        Some(result)
    }
}

struct Node<'a> {
    routes: BTreeMap<usize, crate::plan::Step>,
    state: State,
    history: History<'a>,
    path: Vec<usize>,
}

type Priority = (bool, bool, usize, usize, bool, Reverse<usize>, usize);
type Signature<'a> = (
    usize,
    Option<(usize, u16)>,
    Vec<&'a str>,
    BTreeSet<&'a str>,
    Vec<&'a str>,
    Vec<bool>,
    Vec<bool>,
    Vec<(Option<usize>, Option<super::Clock>)>,
    BTreeMap<usize, Option<super::machine::Cursor>>,
);
#[derive(Hash, PartialEq, Eq)]
enum Position {
    Objects(Vec<u8>),
    Decisions {
        room: i16,
        parents: Vec<u16>,
        commands: Vec<usize>,
    },
}
type Projection<'a> = (
    Position,
    Vec<bool>,
    Vec<&'a str>,
    BTreeSet<&'a str>,
    Vec<(usize, usize)>,
);
type Branch<'a> = (std::rc::Rc<Node<'a>>, std::vec::IntoIter<usize>);

#[derive(Default, serde::Serialize)]
struct Search {
    #[serde(skip_serializing_if = "Option::is_none")]
    navigation: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parser: Option<Value>,
    expanded: usize,
    duplicates: usize,
    generated: usize,
    pending: usize,
    death_prunes: usize,
    violation_prunes: usize,
    impossible_prunes: usize,
    last_progress_probe: usize,
}

// Exact snapshots deduplicate branches with equivalent obligations. The smaller
// projection of the position and goals affects priority only.
struct Frontier<'a> {
    search: Search,
    pending: BTreeMap<Priority, VecDeque<Branch<'a>>>,
    seen: HashMap<Signature<'a>, Seen>,
    visited: HashSet<Projection<'a>>,
    facts: &'a BTreeSet<Leaf>,
    index: &'a Index,
    scheduler: Option<schedule::Scheduler<'a>>,
    monitor: &'a Monitor<'a>,
    goals: &'a Goals,
    depth: usize,
}

impl<'a> Frontier<'a> {
    fn expand(
        &mut self,
        vm: &mut Vm,
        h: History<'a>,
        path: Vec<usize>,
        ready: Vec<Job>,
        turn: &crate::vm::Turn,
    ) {
        let n = path.len();
        let left = self.depth - n;
        let index = self.index;
        let state = vm.state();
        let missed = self
            .scheduler
            .as_ref()
            .and_then(|_| path.last())
            .and_then(|&id| index.world.missed_pickup(vm.memory(), id));
        let signature = (
            n,
            missed,
            h.times.keys().copied().collect::<Vec<_>>(),
            h.live_missing.clone(),
            h.early.keys().copied().collect::<Vec<_>>(),
            h.previous.clone(),
            h.prepared.clone(),
            h.rules
                .iter()
                .map(|r| (r.start, r.clock))
                .collect::<Vec<_>>(),
            h.cursors.clone(),
        );
        let table = self
            .seen
            .entry(signature)
            .or_insert_with(|| Seen::new(Mask::new(&[], false)));
        if !table.add(std::slice::from_ref(state.snapshot()))[0] {
            self.search.duplicates += 1;
            return;
        }
        self.search.expanded += 1;
        let prep = index.preparations(vm, left);
        let view = View {
            vm,
            text: &turn.text,
            visited: &turn.visited,
            ended: turn.ended,
        };
        let ranks = self
            .scheduler
            .as_ref()
            .map(|s| s.rank(&view, &h, &ready, left, n, missed));
        let mut distance = None;
        let mut commands: BTreeSet<_> = prep.iter().copied().collect();
        let mut repeat = false;
        let mut recovery = BTreeSet::new();
        for job in ready {
            let (facts, via) = self.goals.target(job, self.monitor, &h);
            if facts.is_empty() && ranks.is_none() {
                continue;
            }
            if let Some(cost) = index.distance(vm, facts, left) {
                distance = Some(distance.map_or(cost, |d: usize| d.min(cost)));
            }
            let suggestions = match &ranks {
                None => index.suggestions(vm, facts, left, via),
                Some(schedule) => schedule.jobs.get(&job).cloned().unwrap_or_default(),
            };
            repeat |= turn.random
                && path.last().is_some_and(|&id| {
                    suggestions.contains(&id) && facts.iter().any(|fact| index.retry(vm, id, fact))
                });
            if ranks.is_some()
                && let Job::Step(i) = job
                && let Some(Some(cursor)) = h.cursors.get(&i)
                && h.achieved.contains(&(i, cursor.state))
                && self.monitor.machines[&i].states[cursor.state]
                    .target
                    .as_ref()
                    .is_some_and(|target| !target.holds(&view))
            {
                recovery.extend(suggestions.iter().copied());
            }
            if ranks.as_ref().is_some_and(|s| s.borrowers.contains(&job)) {
                recovery.extend(suggestions.iter().copied());
            }
            commands.extend(suggestions);
        }
        let (mut repairs, missing, stalled) = index.world.repairs(&commands);
        for test in missing {
            repairs.extend(index.suggestions(vm, &[test], left, None));
        }
        repairs.retain(|id| !commands.contains(id));
        let distance = distance.unwrap_or_default();
        if !commands.is_empty() || !repairs.is_empty() {
            let mem = vm.memory();
            let world = (
                if self.scheduler.is_some() {
                    Position::Decisions {
                        room: goal::global(mem, 0),
                        parents: self
                            .facts
                            .iter()
                            .filter_map(|fact| match fact {
                                Leaf::Parent(item, p) if *p != 0 => {
                                    Some(crate::objects::parent(mem, *item))
                                }
                                _ => None,
                            })
                            .collect(),
                        commands: commands.iter().copied().collect(),
                    }
                } else {
                    Position::Objects(mem[crate::objects::entries(mem)].to_vec())
                },
                self.facts
                    .iter()
                    .map(|l| l.holds(&view))
                    .collect::<Vec<_>>(),
                h.times.keys().copied().collect::<Vec<_>>(),
                h.live_missing.clone(),
                h.cursors
                    .iter()
                    .filter_map(|(&i, c)| c.map(|c| (i, c.state)))
                    .collect(),
            );
            let fresh = self.visited.insert(world);
            // Keep speculative detours outside the world projection.
            let (routes, continuation) = index.world.offers(&commands, &repairs);
            // Ordinary moves can advance the same queue while pursuing another goal.
            let (advance, work): (Vec<_>, Vec<_>) = commands
                .into_iter()
                .partition(|&id| index.advances_turns(id));
            let node = std::rc::Rc::new(Node {
                routes,
                state,
                history: h,
                path,
            });
            let only_clock = work.is_empty();
            let mut buckets = if let Some(schedule) = ranks {
                schedule.order(work, advance, &prep, &recovery, continuation)
            } else {
                vec![(true, work), (only_clock, advance)]
            };
            if !repairs.is_empty() {
                // Defer a repeat of the refused move until the repair has had a turn.
                if stalled {
                    for (productive, _) in &mut buckets {
                        *productive = false;
                    }
                }
                buckets.insert(0, (stalled, repairs.into_iter().collect()));
            }
            for (productive, candidates) in buckets {
                if candidates.is_empty() {
                    continue;
                }
                let priority = (
                    productive,
                    fresh || repeat,
                    node.history.progress(),
                    node.history.achieved.len(),
                    repeat,
                    Reverse(n + distance + usize::from(!prep.is_empty())),
                    n,
                );
                self.search.generated += candidates.len();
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
    mode: Mode,
) -> Result<Value> {
    let oracle: Model = serde_json::from_str(oracle)?;
    let mut vm = goal::boot(story, seed)?;
    let (mut monitor, mut history) = Monitor::new(&oracle, &vm)?;
    if mode == Mode::Scaffold {
        monitor.machines.retain(|_, m| m.constraints_only());
        history
            .cursors
            .retain(|i, _| monitor.machines.contains_key(i));
    }
    let goals = Goals::compile(&monitor, &history);
    let causal = matches!(mode, Mode::Causal | Mode::Destination);
    let model: Value = serde_json::from_str(model)?;
    let mut parser = if mode == Mode::Destination && model.get("schema").is_some() {
        match crate::parser::Grounding::new(&model, &vm.game) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("parser observations unavailable: {e}");
                None
            }
        }
    } else {
        None
    };
    let (mut index, facts) = goals.ground(model, &vm, &monitor, seed, causal)?;
    if mode == Mode::Destination {
        index.world.enable_navigation();
    }
    let scheduler = causal.then(|| schedule::Scheduler::new(&monitor, &goals, &index));
    let trace = std::env::var_os("INVISISOLVER_TRACE").is_some();
    let mut frontier = Frontier {
        search: Search::default(),
        pending: BTreeMap::new(),
        seen: HashMap::new(),
        visited: HashSet::new(),
        facts: &facts,
        index: &index,
        scheduler,
        monitor: &monitor,
        goals: &goals,
        depth,
    };
    let mut best = vec![];
    let mut score = (0, 0);
    let mut executed = 0;
    let mut won = false;
    let mut limited = false;
    let start = Instant::now();
    let mut next = Some((history, Vec::<usize>::new(), None::<Step>));
    loop {
        if let Some((mut h, path, step)) = next.take() {
            let command = path.last().map(|&id| (id, index.commands[id].as_str()));
            let (turn, reads) = match (command, parser.as_mut(), step.as_ref()) {
                (Some(cmd), Some(p), Some(route)) => p.execute(
                    &mut vm,
                    &monitor.watch,
                    Crossings::default(),
                    cmd,
                    Some(route.actor()),
                    trace,
                )?,
                (Some(cmd), Some(p), None) => {
                    let (turn, ()) = p.execute(&mut vm, &monitor.watch, (), cmd, None, trace)?;
                    (turn, Default::default())
                }
                (input, _, route) => {
                    if let Some((_, line)) = input {
                        vm.line(line)?;
                    }
                    if route.is_some() {
                        vm.observed(&monitor.watch, Crossings::default())?
                    } else {
                        (vm.run(&monitor.watch)?, Default::default())
                    }
                }
            };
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
                    json!({"path":path.iter().map(|&i|&index.commands[i]).collect::<Vec<_>>(),"response":turn.text,"met":h.times,"live_missing":h.live_missing})
                );
            }
            let death = goal::death_banner(&turn.text);
            index.world.observe_step(
                step,
                &view,
                !death && h.failure.is_none() && !turn.ended && !vm.asks_key(),
                &reads,
            );
            if death {
                frontier.search.death_prunes += 1;
            } else if h.failure.is_some() {
                frontier.search.violation_prunes += 1;
            } else if let Some(ready) = Goals::jobs(&monitor, &h) {
                won = oracle.require.current(&h)
                    && h.rules.iter().all(|r| r.start.is_none())
                    && monitor.win.holds(&view);
                let progress = (h.progress(), h.achieved.len());
                if won || progress.0 > score.0 {
                    frontier.search.last_progress_probe = executed;
                }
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
                    frontier.expand(&mut vm, h, path, ready, &turn);
                }
            } else {
                frontier.search.impossible_prunes += 1;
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
            executed += 1;
            let mut path = node.path.clone();
            path.push(id);
            next = Some((node.history.clone(), path, node.routes.get(&id).cloned()));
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
    let mut search = frontier.search;
    search.pending = search.generated - executed;
    search.parser = parser.map(|p| p.report());
    search.navigation = index.world.navigation_report(audit::atom);
    Ok(json!({
        "passed":won, "seed":seed, "inputs":inputs, "executed":executed,
        "pruned":search.death_prunes + search.violation_prunes + search.impossible_prunes,
        "search":search, "blocked":blocked, "verdict":verdict
    }))
}

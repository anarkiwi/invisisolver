//! Use oracle state predicates as planning targets. Replay decides every result.
use super::{Action, Gate, History, Model, Monitor, Predicate, Run, compare::complement, judge};
use crate::{
    goal::{self, Leaf, Spec, Test, View},
    parser::Blocked,
    plan::{Barrier, Crossings, Index, Step},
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

mod aggregate;
pub(crate) mod audit;
mod explore;
mod schedule;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Scaffold,
    Execute,
    Causal,
    Destination,
    Explore,
    ExploreOnce,
    Interact,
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
    aggregates: Vec<aggregate::Aggregate>,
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
            aggregates: vec![],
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
        syntax: Option<&crate::parser::Syntax>,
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
            .chain(
                self.aggregates
                    .iter()
                    .flat_map(aggregate::Aggregate::placements),
            )
            .collect();
        let spec = Spec::grounding(
            seed,
            &facts,
            match &monitor.never {
                Some(Predicate::Goal(t)) => Some(t.clone()),
                _ => None,
            },
        );
        let mut probe = Vm::new(&vm.game, seed);
        let index = if let Some(syntax) = syntax {
            let mut winning = BTreeSet::new();
            monitor.win.addresses(&mut winning);
            Index::destination(&model, &mut probe, &spec, syntax, &winning)?
        } else {
            Index::ground(model, &mut probe, &spec, inventory)?
        };
        Ok((index, facts))
    }

    // Credit displaced live goals only while a temporary placement is in use.
    // For a shared load, start the loan once another item is staged or held.
    fn loans(
        &self,
        i: usize,
        m: &Monitor,
        h: &History,
        mem: &[u8],
        actor: Option<u16>,
    ) -> BTreeSet<usize> {
        let mut displaced = BTreeSet::new();
        if h.live_missing.is_empty() || m.model.milestones[i].live == Some(true) {
            return displaced;
        }
        let active = |item, dest| {
            let holder = crate::objects::parent(mem, item);
            holder == dest || Some(holder) == actor
        };
        let placements = self.preparation[i]
            .iter()
            .filter(|f| self.steps[i].contains(f));
        for fact in placements.clone() {
            let Leaf::Parent(item, dest) = *fact else {
                continue;
            };
            if dest == 0 || !active(item, dest) {
                continue;
            }
            let siblings = placements.clone().filter_map(|f| match *f {
                Leaf::Parent(other, place) if place == dest && other != item => Some(other),
                _ => None,
            });
            if siblings.clone().next().is_some()
                && !siblings.clone().any(|other| active(other, dest))
            {
                continue;
            }
            for (j, step) in m.model.milestones.iter().enumerate() {
                if h.live_missing.contains(step.id.as_str())
                    && self.steps[j]
                        .iter()
                        .any(|target| Index::conflicts(fact, target))
                {
                    displaced.insert(j);
                }
            }
        }
        displaced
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

type Barriers = BTreeMap<usize, BTreeSet<Barrier>>;

struct Node<'a> {
    helpers: BTreeMap<usize, BTreeSet<Leaf>>,
    access: Barriers,
    blocked: Blocked,
    routes: BTreeMap<usize, crate::plan::Step>,
    state: State,
    history: History<'a>,
    path: Vec<usize>,
}

type Priority = (
    bool,
    Option<aggregate::Rank>,
    bool,
    bool,
    bool,
    usize,
    usize,
    bool,
    Reverse<usize>,
    usize,
);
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
type Source<'a> = (std::rc::Rc<Node<'a>>, Priority, usize);
struct Branch<'a> {
    node: std::rc::Rc<Node<'a>>,
    commands: std::vec::IntoIter<usize>,
    ordering_repair: bool,
}

#[derive(Default, serde::Serialize)]
struct Recovery {
    suppressed: usize,
    deferred: usize,
    clearing: usize,
    assisted: usize,
    delivered: usize,
    opened: usize,
}

#[derive(Default, serde::Serialize)]
struct Search {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    aggregates: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interactions: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exploration: Option<explore::Exploration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    navigation: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parser: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<Recovery>,
    expanded: usize,
    duplicates: usize,
    generated: usize,
    pending: usize,
    death_prunes: usize,
    violation_prunes: usize,
    impossible_prunes: usize,
    #[serde(skip_serializing_if = "is_zero")]
    ordering_repairs: usize,
    #[serde(skip_serializing_if = "is_zero")]
    counter_continuations: usize,
    #[serde(skip_serializing_if = "is_zero")]
    control_offers: usize,
    #[serde(skip_serializing_if = "is_zero")]
    interlock_offers: usize,
    last_progress_probe: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

// Exact snapshots deduplicate branches with equivalent obligations. The smaller
// projection of the position and goals affects priority only.
struct Frontier<'a> {
    contributions: aggregate::Routes,
    interactions: Option<crate::plan::Interactions>,
    recovery: Recovery,
    clear: Option<(usize, Vec<usize>)>,
    helpers: BTreeMap<usize, BTreeSet<Leaf>>,
    access: Barriers,
    blocked: Blocked,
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
    fn command(&self, id: usize) -> &str {
        self.index
            .commands
            .get(id)
            .map(String::as_str)
            .unwrap_or_else(|| {
                self.interactions
                    .as_ref()
                    .unwrap()
                    .command(id - self.index.commands.len())
            })
    }

    // Repair a forbidden first occurrence at the prompt before it happened.
    fn prevent_early(
        &mut self,
        vm: &mut Vm,
        h: &History,
        parent: std::rc::Rc<Node<'a>>,
        priority: Priority,
        failed: usize,
    ) {
        let n = parent.path.len() + 1;
        if n >= self.depth {
            return;
        }
        vm.restore(&parent.state);
        let mut commands = BTreeSet::new();
        for (i, step) in self.monitor.model.milestones.iter().enumerate() {
            if step.rising
                || h.early.get(step.id.as_str()) != Some(&n)
                || !matches!(&self.monitor.tests[i], Predicate::All(_))
            {
                continue;
            }
            for fact in &self.goals.steps[i] {
                if let Leaf::Flag(id, bit, set) = *fact
                    && crate::objects::flag(vm.memory(), id, bit) == set
                {
                    let inverse = Leaf::Flag(id, bit, !set);
                    commands.extend(
                        self.index
                            .suggestions(vm, &[inverse], 1, None)
                            .into_iter()
                            .filter(|&cmd| cmd != failed && !parent.blocked.contains(cmd)),
                    );
                }
            }
        }
        if !commands.is_empty() {
            self.search.generated += commands.len();
            self.search.ordering_repairs += commands.len();
            self.pending
                .entry(priority)
                .or_default()
                .push_front(Branch {
                    node: parent,
                    commands: commands.into_iter().collect::<Vec<_>>().into_iter(),
                    ordering_repair: true,
                });
        }
    }

    fn expand(
        &mut self,
        vm: &mut Vm,
        h: History<'a>,
        path: Vec<usize>,
        ready: Vec<Job>,
        turn: &crate::vm::Turn,
        before: Option<&State>,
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
        let mut prep = index.preparations(vm, left);
        let view = View {
            vm,
            text: &turn.text,
            visited: &turn.visited,
            ended: turn.ended,
        };
        // Retrieve active portable safeguards left on the far side of an inventory gate.
        if before.is_some_and(|state| index.world.entered_unladen(vm, state)) {
            for (held, on) in &index.protections.activations {
                if let Leaf::Parent(item, _) = *held
                    && crate::objects::parent(vm.memory(), item)
                        == crate::goal::global(vm.memory(), 0) as u16
                    && on.holds(&view)
                {
                    prep.extend(index.suggestions(vm, std::slice::from_ref(held), left, None));
                }
            }
        }
        let ranks = self
            .scheduler
            .as_ref()
            .map(|s| s.rank(&view, &h, &ready, left, n, missed));
        let mut distance = None;
        let mut commands: BTreeSet<_> = prep.iter().copied().collect();
        let mut repeat = false;
        let mut counter = false;
        let mut borrowed = BTreeSet::new();
        let mut recovery = BTreeSet::new();
        if !h.live_missing.is_empty()
            && let Some(target) = index.protections.substitute(&view)
        {
            for (i, step) in self.monitor.model.milestones.iter().enumerate() {
                if h.live_missing.contains(step.id.as_str())
                    && self.goals.steps[i]
                        .iter()
                        .any(|f| Index::conflicts(f, target))
                {
                    borrowed.insert(i);
                }
            }
        }
        let mut directed = BTreeMap::new();
        for &job in &ready {
            let (facts, via) = self.goals.target(job, self.monitor, &h);
            if facts.is_empty() && ranks.is_none() {
                continue;
            }
            if let Some(cost) = index.distance(vm, facts, left) {
                distance = Some(distance.map_or(cost, |d: usize| d.min(cost)));
            }
            let mut suggestions = match &ranks {
                None => index.suggestions(vm, facts, left, via),
                Some(schedule) => schedule.jobs.get(&job).cloned().unwrap_or_default(),
            };
            if job == Job::Win {
                suggestions.extend(index.world.outcomes(vm.memory(), left));
                directed = self
                    .contributions
                    .offers(&self.goals.aggregates, index, &view, left);
                suggestions.extend(directed.keys().copied());
            }
            if facts.iter().any(|f| matches!(f, Leaf::Here(_)))
                && suggestions.iter().any(|&id| index.advances_turns(id))
            {
                repeat = true;
                recovery.extend(
                    suggestions
                        .iter()
                        .copied()
                        .filter(|&id| index.advances_turns(id)),
                );
            }
            repeat |= turn.random
                && path.last().is_some_and(|&id| {
                    suggestions.contains(&id) && facts.iter().any(|fact| index.retry(vm, id, fact))
                });
            if let (Some(prior), Some(&id), Job::Step(i)) = (before, path.last(), job)
                && suggestions.contains(&id)
                && index.advances_counter(
                    id,
                    prior,
                    vm,
                    facts.iter().chain(&self.goals.preparation[i]),
                )
            {
                counter = true;
                recovery.insert(id);
            }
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
            if before.is_some()
                && prep.is_empty()
                && !suggestions.is_empty()
                && let Job::Step(i) = job
            {
                let loans =
                    self.goals
                        .loans(i, self.monitor, &h, vm.memory(), index.world.primary());
                if !loans.is_empty() {
                    borrowed.extend(loans);
                    recovery.extend(suggestions.iter().copied());
                }
            }
            if ranks.as_ref().is_some_and(|s| s.borrowers.contains(&job)) {
                recovery.extend(suggestions.iter().copied());
            }
            commands.extend(suggestions);
        }
        self.search.counter_continuations += usize::from(counter);
        repeat |= counter;
        let (mut repairs, missing, mut stalled) = index.world.repairs(&commands);
        let mut postponed = BTreeSet::new();
        for (&id, barriers) in &self.access {
            if !commands.contains(&id) {
                continue;
            }
            let mut alternatives = BTreeSet::new();
            for &barrier in barriers {
                for (cmd, guards) in index.world.enablers(vm, barrier) {
                    let mut enabled = true;
                    for guard in guards.iter().filter(|g| !g.holds(&view)) {
                        enabled = false;
                        alternatives.extend(index.suggestions(
                            vm,
                            std::slice::from_ref(guard),
                            left,
                            None,
                        ));
                    }
                    if enabled {
                        alternatives.extend(cmd);
                    }
                }
            }
            alternatives.retain(|&other| other != id && !self.blocked.contains(other));
            if !alternatives.is_empty() {
                if !self.blocked.contains(id) {
                    commands.remove(&id);
                    postponed.insert(id);
                }
                repairs.extend(alternatives);
                stalled |= commands.is_empty() || commands.len() == 1 && commands.contains(&id);
            }
        }
        self.helpers.retain(|id, _| commands.contains(id));
        for (&id, pickups) in &self.helpers {
            let mut paths = pickups
                .iter()
                .flat_map(|f| index.world.routes(vm.memory(), f, left.saturating_sub(1)))
                .filter(|p| {
                    p.first()
                        .is_some_and(|&first| first != id && !self.blocked.contains(first))
                })
                .collect::<Vec<_>>();
            if let Some(closest) = paths.iter().map(Vec::len).min() {
                paths.retain(|p| p.len() == closest);
                repairs.extend(paths.into_iter().map(|p| p[0]));
                self.recovery.assisted += 1;
                repeat |= commands.len() == 1;
                stalled |= commands.len() == 1;
                if !self.blocked.contains(id) {
                    commands.remove(&id);
                    postponed.insert(id);
                }
            }
        }
        if let Some((placement, pickups)) = self.clear.take()
            && repairs.contains(&placement)
            && !self.blocked.contains(placement)
            && !commands.contains(&placement)
            && pickups.iter().any(|&id| !self.blocked.contains(id))
        {
            repairs.remove(&placement);
            repairs.extend(pickups);
            postponed.insert(placement);
            self.recovery.clearing += 1;
        }
        self.recovery.deferred += postponed.len();
        for test in missing {
            repairs.extend(index.suggestions(vm, &[test], left, None));
        }
        repairs.retain(|id| !commands.contains(id) && !postponed.contains(id));
        if !self.blocked.is_empty() {
            let total = commands.len() + repairs.len();
            commands.retain(|id| !self.blocked.contains(*id));
            repairs.retain(|id| !self.blocked.contains(*id));
            self.recovery.suppressed += total - commands.len() - repairs.len();
        }
        let choice = index
            .world
            .regulate(vm.memory(), left, path.last().copied())
            .filter(|id| !self.blocked.contains(*id))
            .inspect(|_| self.search.control_offers += 1)
            .or_else(|| {
                index
                    .world
                    .interlock_offer(
                        vm.memory(),
                        left,
                        ready
                            .iter()
                            .flat_map(|&j| self.goals.target(j, self.monitor, &h).0),
                        &path,
                    )
                    .filter(|id| !self.blocked.contains(*id))
                    .inspect(|_| self.search.interlock_offers += 1)
            });
        if let Some(id) = choice {
            postponed.append(&mut commands);
            postponed.append(&mut repairs);
            postponed.remove(&id);
            repairs.insert(id);
            stalled = true;
            repeat = true;
        }
        let distance = distance.unwrap_or_default();
        let mut local = BTreeMap::new();
        if let Some(explore) = &mut self.search.exploration {
            local = index.world.local_exits(vm.memory());
            local.retain(|id, step| {
                !self.blocked.contains(*id)
                    && !commands.contains(id)
                    && !repairs.contains(id)
                    && !postponed.contains(id)
                    && explore.local(vm.memory(), *id, step)
            });
        }
        let interactions = self
            .interactions
            .as_mut()
            .map(|flow| flow.offers(&view, &index.world, index.commands.len()))
            .unwrap_or_default();
        if !commands.is_empty()
            || !repairs.is_empty()
            || !postponed.is_empty()
            || !local.is_empty()
            || !interactions.is_empty()
        {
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
            let (mut routes, continuation) = index.world.offers(&commands, &repairs);
            let probes: Vec<_> = local.keys().copied().collect();
            directed.retain(|id, _| commands.remove(id));
            routes.append(&mut local);
            // Ordinary moves can advance the same queue while pursuing another goal.
            let (advance, work): (Vec<_>, Vec<_>) = commands
                .into_iter()
                .partition(|&id| index.advances_turns(id) && !recovery.contains(&id));
            let node = std::rc::Rc::new(Node {
                helpers: std::mem::take(&mut self.helpers),
                access: std::mem::take(&mut self.access),
                blocked: std::mem::take(&mut self.blocked),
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
            buckets.push((false, postponed.into_iter().collect()));
            let scheduled = buckets.into_iter().map(|(productive, candidates)| {
                let (novel, deferred) = if let Some(explore) = &mut self.search.exploration {
                    candidates
                        .into_iter()
                        .partition(|&id| explore.offer(mem, id, node.routes.get(&id)))
                } else {
                    (candidates, Vec::new())
                };
                (None, productive, novel, deferred)
            });
            let transfers = directed
                .into_iter()
                .map(|(id, rank)| (Some(rank), true, vec![id], vec![]));
            for (rank, productive, novel, deferred) in scheduled.chain(transfers).chain([
                (None, false, probes, vec![]),
                (None, false, interactions, vec![]),
            ]) {
                for (preferred, candidates) in [(true, novel), (false, deferred)] {
                    if candidates.is_empty() {
                        continue;
                    }
                    let priority = (
                        preferred,
                        rank,
                        candidates[0] < index.commands.len(),
                        productive,
                        fresh || repeat,
                        node.history.progress() + borrowed.len(),
                        node.history.achieved.len(),
                        repeat,
                        Reverse(n + distance + usize::from(!prep.is_empty())),
                        n,
                    );
                    self.search.generated += candidates.len();
                    self.pending.entry(priority).or_default().push_back(Branch {
                        node: node.clone(),
                        commands: candidates.into_iter(),
                        ordering_repair: false,
                    });
                }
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
    let mut goals = Goals::compile(&monitor, &history);
    let explore = matches!(mode, Mode::Explore | Mode::ExploreOnce | Mode::Interact);
    let navigation = explore || mode == Mode::Destination;
    let causal = navigation || mode == Mode::Causal;
    let model: Value = serde_json::from_str(model)?;
    let mut parser = if navigation && model.get("schema").is_some() {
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
    let interactions = if mode == Mode::Interact {
        goals.aggregates = aggregate::Aggregate::candidates(&model, &vm, &goals.win);
        let p = parser
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("interactions require live parser bindings"))?;
        Some(crate::plan::Interactions::new(&model, &vm, &p.syntax)?)
    } else {
        None
    };
    let (mut index, facts) = goals.ground(
        model,
        &vm,
        &monitor,
        seed,
        causal,
        parser.as_ref().map(|p| &p.syntax),
    )?;
    if navigation {
        index.world.enable_navigation();
        monitor.watch.extend(index.protections.redirects());
    }
    let scheduler = causal.then(|| schedule::Scheduler::new(&monitor, &goals, &index));
    let trace = std::env::var_os("INVISISOLVER_TRACE").is_some();
    let mut frontier = Frontier {
        contributions: aggregate::Routes::default(),
        interactions,
        clear: None,
        helpers: BTreeMap::new(),
        access: BTreeMap::new(),
        blocked: Blocked::default(),
        search: Search {
            exploration: explore.then(explore::Exploration::default),
            ..Search::default()
        },
        recovery: Recovery::default(),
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
    let track_score = explore
        && story[0] == 3
        && !goal::timed(story)
        && goals.win.iter().any(|l| {
            matches!(
                l,
                Leaf::Global(
                    1,
                    goal::Compare::Eq | goal::Compare::Ge | goal::Compare::Gt,
                    _
                )
            )
        });
    let mut score = (0, 0, i16::MIN);
    let mut executed = 0;
    let mut won = false;
    let mut limited = false;
    let mut saturated = false;
    let start = Instant::now();
    let mut next = Some((history, Vec::<usize>::new(), None::<Step>, None::<Source>));
    loop {
        if let Some((mut h, path, step, source)) = next.take() {
            let line = path.last().map(|&id| frontier.command(id).to_owned());
            let command = path.last().copied().zip(line.as_deref());
            let (turn, reads) = match (command, parser.as_mut(), step.as_ref()) {
                (Some(cmd), Some(p), route) => p.execute(
                    &mut vm,
                    &monitor.watch,
                    Crossings::recording(frontier.interactions.is_some()),
                    cmd,
                    route.map(Step::actor),
                    trace,
                )?,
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
                    json!({"path":path.iter().map(|&i|frontier.command(i)).collect::<Vec<_>>(),"response":turn.text,"met":h.times,"live_missing":h.live_missing})
                );
            }
            if let Some(p) = &mut parser {
                if let (Some(flow), Some(&id)) = (&mut frontier.interactions, path.last()) {
                    flow.observe(
                        id.checked_sub(index.commands.len()),
                        &p.before,
                        &view,
                        reads.writes.as_deref().unwrap_or_default(),
                        p.hit,
                    );
                }
                frontier.blocked = std::mem::take(&mut p.blocked);
                frontier.access.retain(|_, gates| {
                    gates.retain(|&b| {
                        frontier.recovery.opened += usize::from(b.condition().holds(&view));
                        index.world.closed(&vm, b)
                    });
                    !gates.is_empty()
                });
                if let Some((id, line)) = command {
                    if let Some(explore) = &mut frontier.search.exploration {
                        explore.learn(&p.before, id, step.as_ref(), reads.attributes(&vm));
                    }
                    frontier.clear = p
                        .hit
                        .and_then(|hit| index.world.obstruction(&vm, id, hit, &reads))
                        .map(|pickup| (id, pickup));
                    frontier.access.remove(&id);
                    let barriers = index.world.blocked_access(&vm, &p.refused, &reads);
                    for &barrier in &barriers {
                        p.prerequisites(
                            line,
                            audit::atom(&barrier.condition()),
                            index
                                .world
                                .enablers(&vm, barrier)
                                .flat_map(|(_, tests)| tests)
                                .filter(|t| !t.holds(&view))
                                .map(audit::atom),
                        );
                    }
                    frontier.helpers.remove(&id);
                    if !barriers.is_empty() {
                        frontier.access.insert(id, barriers);
                    } else if !p.refused.is_empty() {
                        let pickups = index.world.assistants(vm.memory(), id, &p.refused);
                        if !pickups.is_empty() {
                            frontier.helpers.insert(id, pickups);
                        }
                    }
                    if p.delivered.is_some_and(|who| index.world.actor(who)) {
                        frontier.recovery.delivered += 1;
                    }
                }
            }
            let death = goal::death_banner(&turn.text);
            let safe = !death && h.failure.is_none() && !turn.ended && !vm.asks_key();
            if safe && step.is_some() {
                index.protections.observe_arrival(&view);
            }
            index.world.observe_step(step, &view, safe, &reads);
            if death {
                frontier.search.death_prunes += 1;
            } else if h.failure.is_some() {
                frontier.search.violation_prunes += 1;
            } else if let Some(ready) = Goals::jobs(&monitor, &h) {
                won = oracle.require.current(&h)
                    && h.rules.iter().all(|r| r.start.is_none())
                    && monitor.win.holds(&view);
                let progress = (
                    h.progress(),
                    h.achieved.len(),
                    if track_score {
                        goal::global(vm.memory(), 1)
                    } else {
                        i16::MIN
                    },
                );
                if won || progress.0 > score.0 || (track_score && progress > score) {
                    frontier.search.last_progress_probe = executed;
                }
                if won || progress > score {
                    score = progress;
                    best = path.clone();
                    frontier.search.aggregates = goals
                        .aggregates
                        .iter()
                        .map(|a| a.report(vm.memory()))
                        .collect();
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
                    let before = source.as_ref().map(|(parent, _, _)| &parent.state);
                    frontier.expand(&mut vm, h, path, ready, &turn, before);
                }
            } else {
                frontier.search.impossible_prunes += 1;
                if let Some((parent, priority, failed)) = source {
                    frontier.prevent_early(&mut vm, &h, parent, priority, failed);
                }
            }
        }
        if executed >= budget {
            break;
        }
        let Some(mut bucket) = frontier.pending.last_entry() else {
            break;
        };
        let priority = *bucket.key();
        if !priority.0 && matches!(mode, Mode::ExploreOnce | Mode::Interact) {
            saturated = true;
            break;
        }
        let Branch {
            node,
            commands,
            ordering_repair,
        } = bucket.get_mut().front_mut().unwrap();
        if let Some(id) = commands.next() {
            vm.restore(&node.state);
            frontier.helpers.clone_from(&node.helpers);
            frontier.access.clone_from(&node.access);
            if let Some(p) = &mut parser {
                p.blocked.clone_from(&node.blocked);
            }
            executed += 1;
            if let Some(explore) = &mut frontier.search.exploration {
                explore.retried += usize::from(!priority.0);
                if executed.is_power_of_two() || executed == budget {
                    eprintln!(
                        "explore {executed}/{budget} commands, {} retries, {:.1} commands/s",
                        explore.retried,
                        executed as f64 / start.elapsed().as_secs_f64()
                    );
                }
            }
            let mut path = node.path.clone();
            path.push(id);
            next = Some((
                node.history.clone(),
                path,
                node.routes.get(&id).cloned(),
                (navigation && !*ordering_repair).then(|| (node.clone(), priority, id)),
            ));
        } else {
            bucket.get_mut().pop_front();
            if bucket.get().is_empty() {
                bucket.remove();
            }
        }
    }
    let inputs = best
        .into_iter()
        .map(|i| frontier.command(i).to_owned())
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
    let blocked=(!won).then(||json!({"reason":if executed>=budget{"budget"}else if saturated{"novelty"}else if limited{"depth"}else{"frontier"},"ready":verdict["ready"],"waiting":verdict["blocked"]}));
    let mut search = frontier.search;
    search.interactions = frontier.interactions.map(|f| f.report());
    search.pending = search.generated - executed;
    search.recovery = parser.as_ref().map(|_| frontier.recovery);
    search.parser = parser.map(|p| p.report());
    search.navigation = index.world.navigation_report(audit::atom);
    Ok(json!({
        "passed":won, "seed":seed, "inputs":inputs, "executed":executed,
        "pruned":search.death_prunes + search.violation_prunes + search.impossible_prunes,
        "search":search, "blocked":blocked, "verdict":verdict
    }))
}

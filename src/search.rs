//! Bounded breadth-first search over literal commands, on forks of one machine.
mod discovery;
use crate::{
    goal::{self, View},
    objects,
    vm::{Game, State, Turn, Vm},
};
use anyhow::{Result, bail, ensure};
use dezorkify::{Mask, Seen};
use discovery::{Guards, Resolution, Scratch, Trace};
use rayon::prelude::*;
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::Instant,
};

/// Commands that run before their results are looked at.
pub(crate) const BATCH: usize = 256;

pub(crate) enum Goal {
    /// The story prints this.
    Text(String),
    /// The first global of a V3 story names this room at a prompt.
    Room(String),
    /// The instruction at this address runs.
    Pc(usize),
    Test(Arc<goal::Objective>),
}

impl Goal {
    pub fn parse(spec: &str) -> Result<Self> {
        ensure!(!spec.is_empty(), "empty goal");
        if let Some(name) = spec.strip_prefix("room=") {
            return Ok(Self::Room(name.into()));
        }
        Ok(match spec.strip_prefix('@') {
            Some(pc) => Self::Pc(usize::from_str_radix(pc, 16)?),
            None => Self::Text(spec.to_owned()),
        })
    }

    fn watch(&self) -> BTreeSet<usize> {
        match self {
            Self::Pc(pc) => BTreeSet::from([*pc]),
            Self::Test(objective) => objective.watch.clone(),
            _ => BTreeSet::new(),
        }
    }
}

pub(crate) enum Outcome {
    Hit,
    Next(State),
    End,
}

/// Which states count as the same.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Policy {
    /// All that a later turn depends on.
    Exact,
    /// The object table and the first global, which is the room of a V3 story.
    World,
    /// The object table, the globals, the stack and the random numbers.
    WorldGlobals,
    /// Suppress observed failures until an input changes.
    Discovery,
}

impl Policy {
    pub fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "exact" => Self::Exact,
            "discovery" => Self::Discovery,
            "world" => Self::World,
            "world-globals" => Self::WorldGlobals,
            _ => bail!("unknown policy {name}"),
        })
    }
}

/// The states that a search has met.
enum Met {
    Machine(Seen),
    Objects(HashSet<Vec<u8>>, [std::ops::Range<usize>; 2]),
}

impl Met {
    fn new(policy: Policy, game: &Game, mem: &[u8]) -> Self {
        let objects = objects::entries(mem);
        let globals = objects::globals(mem);
        let fixed = game.program.story().layout().static_base;
        match policy {
            Policy::Exact | Policy::Discovery => Self::Machine(Seen::new(Mask::new(&[], false))),
            Policy::World => Self::Objects(HashSet::new(), [objects, globals..globals + 2]),
            Policy::WorldGlobals => {
                let mut kept = [objects, globals..globals + 480];
                kept.sort_by_key(|r| r.start);
                let mut ranges = Vec::new();
                let mut from = 0;
                for range in kept {
                    ranges.push(from..range.start as u32);
                    from = range.end as u32;
                }
                ranges.push(from..fixed);
                Self::Machine(Seen::new(Mask::new(&ranges, false)))
            }
        }
    }

    /// Whether each state is new.
    fn add(&mut self, states: &[&State]) -> Vec<bool> {
        match self {
            Self::Machine(seen) => {
                let snapshots: Vec<_> = states.iter().map(|s| s.snapshot().clone()).collect();
                seen.add(&snapshots)
            }
            Self::Objects(seen, ranges) => states
                .iter()
                .map(|s| {
                    let memory = s.snapshot().memory();
                    seen.insert(
                        ranges
                            .iter()
                            .flat_map(|r| &memory[r.clone()])
                            .copied()
                            .collect(),
                    )
                })
                .collect(),
        }
    }
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Level {
    frontier: usize,
    skipped: usize,
    skipped_deaths: usize,
    executed: usize,
    deaths: usize,
    idle: usize,
    ended: usize,
    hits: usize,
    duplicates: usize,
    fresh: usize,
    unchanged_world: usize,
}

/// What a search spent.
#[derive(Default)]
pub(crate) struct Work {
    pub report: bool,
    pub levels: Vec<Level>,
    pub resolutions: Vec<Resolution>,
    pub depth: usize,
    pub turns: usize,
    pub executed: usize,
}

pub(crate) struct Search<'a> {
    pub game: &'a Arc<Game>,
    pub seed: u32,
    pub goal: &'a Goal,
    pub policy: Policy,
    pub commands: &'a [String],
    /// The most states to keep.
    pub states: usize,
    /// The most commands to run.
    pub budget: usize,
}

struct Node {
    guards: Option<Box<Guards>>,
    resolution: Option<Box<Resolution>>,
    state: State,
    parent: Option<(usize, usize)>,
}

/// Run until the story stops and decide the goal.
pub(crate) fn advance(
    vm: &mut Vm,
    goal: &Goal,
    watch: &BTreeSet<usize>,
) -> Result<(Outcome, Turn)> {
    let turn = vm.run(watch)?;
    classify(vm, goal, turn)
}

fn classify(vm: &mut Vm, goal: &Goal, turn: Turn) -> Result<(Outcome, Turn)> {
    let waits = !turn.ended && !vm.asks_key();
    let hit = match goal {
        Goal::Text(text) => turn.text.contains(text),
        Goal::Pc(pc) => turn.visited.contains(pc),
        Goal::Room(name) => waits && vm.room() == *name,
        Goal::Test(objective) => {
            let view = View {
                vm,
                text: &turn.text,
                visited: &turn.visited,
                ended: !waits,
            };
            match objective.check(&view) {
                Some(hit) => hit,
                None => return Ok((Outcome::End, turn)),
            }
        }
    };
    let outcome = match (hit, waits) {
        (true, _) => Outcome::Hit,
        (false, true) => Outcome::Next(vm.state()),
        (false, false) => Outcome::End,
    };
    Ok((outcome, turn))
}

/// Type a command in a state.
pub(crate) fn play(
    vm: &mut Vm,
    state: &State,
    command: &str,
    goal: &Goal,
    watch: &BTreeSet<usize>,
) -> Result<(Outcome, Turn)> {
    vm.restore(state);
    vm.line(command)?;
    advance(vm, goal, watch)
}

impl Search<'_> {
    fn path(
        &self,
        nodes: &mut [Node],
        mut node: usize,
        command: usize,
        work: &mut Work,
    ) -> Vec<String> {
        if let Some(guards) = &nodes[node].guards {
            work.resolutions.extend(guards.resolution(command));
        }
        let mut path = vec![self.commands[command].clone()];
        while let Some((parent, command)) = nodes[node].parent {
            work.resolutions
                .extend(nodes[node].resolution.take().map(|r| *r));
            path.push(self.commands[command].clone());
            node = parent;
        }
        path.reverse();
        work.resolutions.reverse();
        path
    }

    /// Search one depth at a time, in command order.
    pub fn route(
        &self,
        start: State,
        depth: usize,
        work: &mut Work,
    ) -> Result<Option<Vec<String>>> {
        self.route_with(start, depth, work, |_, _| 0..self.commands.len())
    }

    pub fn route_with<I: IntoIterator<Item = usize>>(
        &self,
        start: State,
        depth: usize,
        work: &mut Work,
        mut select: impl FnMut(&State, usize) -> I,
    ) -> Result<Option<Vec<String>>> {
        ensure!(!self.commands.is_empty(), "no commands to search with");
        let begin = Instant::now();
        let watch = self.goal.watch();
        let mut workers: Vec<_> = (0..rayon::current_num_threads().min(BATCH))
            .map(|_| Vm::new(self.game, self.seed))
            .collect();
        workers[0].restore(&start);
        let mut met = Met::new(self.policy, self.game, workers[0].memory());
        met.add(&[&start]);
        let discover = self.policy == Policy::Discovery;
        let mut scratch = Scratch::default();
        let entries = objects::entries(workers[0].memory());
        let globals = objects::globals(workers[0].memory());
        let mut nodes = vec![Node {
            guards: None,
            resolution: None,
            state: start,
            parent: None,
        }];
        let mut level = 0..1;
        for at in 1..=depth {
            let mut next = Vec::new();
            let mut stats = Level {
                frontier: level.len(),
                ..Level::default()
            };
            let base = level.start;
            let mut failures = Vec::new();
            if discover {
                failures.resize_with(level.len(), Guards::default);
                for node in &nodes[level.clone()] {
                    if let Some(guards) = &node.guards {
                        guards.count(&mut stats);
                    }
                }
            }
            let mut edges = level.flat_map(|node| {
                let guards = nodes[node].guards.as_deref();
                select(&nodes[node].state, depth - at + 1)
                    .into_iter()
                    .filter(move |&command| guards.is_none_or(|g| g.allows(command)))
                    .map(move |command| (node, command))
            });
            loop {
                let size = (self.budget - work.executed).min(BATCH);
                let batch: Vec<_> = edges.by_ref().take(size).collect();
                if batch.is_empty() {
                    break;
                }
                let (n, count) = (batch.len(), workers.len());
                let results = workers
                    .par_iter_mut()
                    .enumerate()
                    .flat_map_iter(|(id, vm)| {
                        let jobs = &batch[n * id / count..n * (id + 1) / count];
                        let run = |&(node, command): &(usize, usize)| {
                            let state = &nodes[node].state;
                            let input = &self.commands[command];
                            if !discover {
                                return play(vm, state, input, self.goal, &watch)
                                    .map(|pair| (pair, None));
                            }
                            vm.restore(state);
                            vm.line(input)?;
                            let (turn, trace) = vm.observed(&watch, Trace::default())?;
                            Ok((classify(vm, self.goal, turn)?, Some(trace)))
                        };
                        jobs.iter().map(run).collect::<Vec<_>>()
                    })
                    .collect::<Result<Vec<_>>>()?;
                work.executed += n;
                (work.turns, work.depth) = (work.executed, at);
                eprintln!(
                    "depth={at}/{depth} states={} total={} {:.0} moves/s",
                    nodes.len() + next.len(),
                    work.executed,
                    work.executed as f64 / begin.elapsed().as_secs_f64()
                );
                stats.executed += n;
                if discover {
                    for trace in results.iter().filter_map(|(_, trace)| trace.as_ref()) {
                        scratch.refine(trace);
                    }
                }
                let mut hit = None;
                let mut kept = Vec::new();
                for (i, (edge, ((outcome, turn), trace))) in
                    batch.into_iter().zip(results).enumerate()
                {
                    let (node, command) = edge;
                    let volatile = turn.random || trace.as_ref().is_some_and(|t| t.reset);
                    if let Some(mut trace) = trace {
                        if work.executed >= self.commands.len() {
                            scratch.exclude(&mut trace);
                        }
                        if failures[node - base].observe(
                            command,
                            trace,
                            &turn,
                            &outcome,
                            &nodes[node].state,
                            &mut stats,
                        ) {
                            continue;
                        }
                    }
                    match outcome {
                        Outcome::Hit => {
                            stats.hits += 1;
                            hit.get_or_insert((i, edge));
                        }
                        Outcome::Next(state) => kept.push((edge, state, volatile)),
                        Outcome::End => stats.ended += 1,
                    }
                }
                if work.report || (hit.is_none() && at < depth) {
                    let fresh =
                        met.add(&kept.iter().map(|(_, state, _)| state).collect::<Vec<_>>());
                    for ((edge, state, volatile), new) in kept.into_iter().zip(fresh) {
                        if !new {
                            stats.duplicates += 1;
                            continue;
                        }
                        stats.fresh += 1;
                        if work.report {
                            let changes = nodes[edge.0].state.snapshot().changes(state.snapshot());
                            let changed = changes.iter().any(|r| {
                                let (a, b) = (r.start as usize, r.end as usize);
                                a < entries.end && b > entries.start
                                    || a < globals + 2 && b > globals
                            });
                            stats.unchanged_world += usize::from(!changed);
                        }
                        if at < depth && hit.is_none() {
                            ensure!(
                                nodes.len() + next.len() < self.states,
                                "state budget exceeded"
                            );
                            next.push(Node {
                                state,
                                parent: Some(edge),
                                guards: (discover && !volatile).then(Box::default),
                                resolution: None,
                            });
                        }
                    }
                }
                if let Some((i, (node, command))) = hit {
                    work.turns = work.executed - n + i + 1;
                    let path = self.path(&mut nodes, node, command, work);
                    work.levels.push(stats);
                    return Ok(Some(path));
                }
            }
            work.levels.push(stats);
            if work.executed == self.budget || next.is_empty() {
                break;
            }
            if discover {
                discovery::propagate(self.game, &mut nodes, &mut next, &failures);
            }
            level = nodes.len()..nodes.len() + next.len();
            nodes.append(&mut next);
        }
        Ok(None)
    }
}

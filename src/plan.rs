//! Regress unsatisfied facts through grounded commands at each VM prompt.
mod causal;
mod ir;
use crate::{
    goal::{self, Leaf, Spec, Test, View},
    search::{Policy, Search, Work},
    vm::Vm,
};
use anyhow::{Context, Result, bail, ensure};
pub(crate) use ir::{Barrier, Crossings, Interactions, Step, Sum, derive, interactions, sums};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, VecDeque};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    story_sha256: String,
    rules: Vec<Rule>,
    #[serde(skip)]
    timers: Vec<ir::Timer>,
    #[serde(skip)]
    protections: ir::Safety,
    #[serde(skip)]
    world: ir::World,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    command: String,
    requires: Vec<String>,
    effects: Vec<String>,
}

struct Writer {
    command: usize,
    guards: Vec<Leaf>,
}

/// Regress through the final scans first, then through the initial countdown.
#[derive(Clone, Copy)]
struct Window {
    timer: usize,
    ticks: usize,
    scans: usize,
}

impl Window {
    fn reserve(&mut self, timer: &ir::Timer, command: &str) -> bool {
        if self.scans > 0 {
            self.scans -= 1;
            return true;
        }
        let cost = timer.cost(command).unwrap_or(1);
        if cost >= self.ticks {
            return false;
        }
        self.ticks -= cost;
        true
    }

    fn covers(&self, other: &Self) -> bool {
        self.timer == other.timer && self.scans >= other.scans && self.ticks >= other.ticks
    }
}

pub(crate) struct Index {
    pub(crate) commands: Vec<String>,
    timers: Vec<(Option<usize>, ir::Timer)>,
    pub(crate) protections: ir::Safety,
    pub(crate) world: ir::World,
    writers: Vec<Writer>,
    effects: Vec<Vec<(usize, Leaf)>>,
    producers: HashMap<Leaf, Vec<usize>>,
}

fn persistent(leaf: &Leaf) -> Result<()> {
    ensure!(
        !matches!(
            leaf,
            Leaf::Text(_) | Leaf::Pc(_) | Leaf::Ended | Leaf::Death
        ),
        "expected a prompt state condition, got {leaf:?}"
    );
    Ok(())
}

impl Index {
    pub(crate) fn ground(
        source: serde_json::Value,
        vm: &mut Vm,
        spec: &Spec,
        inventory: bool,
    ) -> Result<Self> {
        let model = ir::load(source, vm, spec, inventory)?;
        Self::ground_model(model, vm, spec)
    }

    pub(crate) fn destination(
        ir: &serde_json::Value,
        vm: &mut Vm,
        spec: &Spec,
        syntax: &crate::parser::Syntax,
        winning: &BTreeSet<usize>,
    ) -> Result<Self> {
        let model = ir::build(ir, vm, spec, true, Some((syntax, winning)))?;
        Self::ground_model(model, vm, spec)
    }

    pub(crate) fn ground_ir(ir: &serde_json::Value, vm: &mut Vm, spec: &Spec) -> Result<Self> {
        let model = ir::from_ir(ir, vm, spec, true)?;
        Self::ground_model(model, vm, spec)
    }

    fn ground_model(model: Model, vm: &mut Vm, spec: &Spec) -> Result<Self> {
        let mut index = Self::compile(vm, model)?;
        let phases = spec.phases();
        let mut facts = vec![];
        for phase in &phases {
            roots(&phase.test, &mut facts)?;
        }
        index.link_comparisons(facts);
        Ok(index)
    }

    pub(crate) fn retry(&self, vm: &Vm, id: usize, fact: &Leaf) -> bool {
        let view = View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        !self.world.arrival(fact)
            && !fact.holds(&view)
            && self.producers.get(fact).is_some_and(|writers| {
                writers.iter().any(|&i| {
                    self.writers[i].command == id
                        && self.writers[i].guards.iter().all(|g| g.holds(&view))
                })
            })
    }

    pub(crate) fn distance(&self, vm: &Vm, roots: &[Leaf], left: usize) -> Option<usize> {
        roots
            .iter()
            .flat_map(|f| self.world.routes(vm.memory(), f, left))
            .filter(|p| !p.is_empty())
            .map(|p| p.len())
            .min()
    }

    pub(crate) fn preparations(&self, vm: &Vm, left: usize) -> Vec<usize> {
        let view = View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        self.protections
            .activations
            .iter()
            .filter(|(held, on)| {
                held.holds(&view) && !on.holds(&view) && !self.protections.disabled(on, &view)
            })
            .flat_map(|(_, on)| self.candidates(vm, &[on], left, true, &mut false))
            .collect()
    }

    pub(crate) fn countdown(&self, vm: &Vm, callback: u16) -> Option<usize> {
        self.timers
            .iter()
            .flat_map(|(_, t)| t.windows(vm.memory()))
            .filter_map(|(id, n)| (id == callback).then_some(n))
            .min()
    }

    pub(crate) fn refinements(
        &self,
        vm: &Vm,
        roots: &[Leaf],
        left: usize,
        via: Option<&Leaf>,
    ) -> Vec<usize> {
        let mut ids = self.suggestions(vm, roots, left, via);
        let facts = roots.iter().collect::<Vec<_>>();
        for id in self.regress(vm, &facts, left, false, &mut false, via) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    pub(crate) fn suggestions(
        &self,
        vm: &Vm,
        roots: &[Leaf],
        left: usize,
        via: Option<&Leaf>,
    ) -> Vec<usize> {
        let mut facts: Vec<_> = roots.iter().collect();
        facts.sort_by_key(|fact| self.world.arrival(fact));
        self.regress(vm, &facts, left, true, &mut false, via)
    }

    fn compile(vm: &Vm, model: Model) -> Result<Self> {
        ensure!(
            model.story_sha256 == vm.game.program.story().sha256(),
            "model is for another story"
        );
        let atom = |s: &String| {
            let Test::Leaf(leaf, _) = Test::atom(s, vm.game.story(), vm)? else {
                unreachable!()
            };
            persistent(&leaf)?;
            Ok(leaf)
        };
        let mut index = Self {
            commands: vec![],
            timers: vec![],
            protections: model.protections,
            world: model.world,
            writers: vec![],
            effects: vec![],
            producers: HashMap::new(),
        };
        let mut ids = HashMap::new();
        let mut intern = |command: String| -> Result<usize> {
            ensure!(
                !command.trim().is_empty() && !command.contains(['\r', '\n']),
                "expected one command line"
            );
            Ok(*ids.entry(command.clone()).or_insert_with(|| {
                index.commands.push(command);
                index.commands.len() - 1
            }))
        };
        index.world.compile(&mut intern)?;
        for rule in model.rules {
            ensure!(
                !rule.effects.is_empty(),
                "missing effects for {:?}",
                rule.command
            );
            let command = intern(rule.command)?;
            let mut guards = rule.requires.iter().map(atom).collect::<Result<Vec<_>>>()?;
            guards.sort_by_key(|leaf| {
                matches!(leaf, Leaf::Global(0, ..) | Leaf::Room(_) | Leaf::Here(_))
            });
            for effect in &rule.effects {
                index
                    .producers
                    .entry(atom(effect)?)
                    .or_default()
                    .push(index.writers.len());
            }
            index.writers.push(Writer { command, guards });
        }
        for timer in model.timers {
            let id = timer.command.clone().map(&mut intern).transpose()?;
            index.timers.push((id, timer));
        }

        index.effects = index.command_effects();
        Ok(index)
    }

    fn link_comparisons<'a>(&'a mut self, facts: Vec<&'a Leaf>) {
        let mut writes = HashMap::<u8, Vec<(i16, usize)>>::new();
        for (effect, ids) in &self.producers {
            if let Leaf::Global(slot, goal::Compare::Eq, value) = *effect {
                writes
                    .entry(slot)
                    .or_default()
                    .extend(ids.iter().map(|&i| (value, i)));
            }
        }
        for guard in self
            .writers
            .iter()
            .flat_map(|w| &w.guards)
            .chain(facts)
            .collect::<BTreeSet<_>>()
        {
            if let Leaf::Global(slot, op, b) = *guard
                && op != goal::Compare::Eq
                && let Some(values) = writes.get(&slot)
            {
                let ids = self.producers.entry(guard.clone()).or_default();
                ids.extend(
                    values
                        .iter()
                        .filter_map(|&(a, id)| op.holds(a, b).then_some(id)),
                );
                ids.sort_unstable();
                ids.dedup();
            }
        }
    }

    /// Each edge from an effect to a missing prerequisite consumes one command.
    fn candidates(
        &self,
        vm: &Vm,
        roots: &[&Leaf],
        left: usize,
        prefer: bool,
        deferred: &mut bool,
    ) -> Vec<usize> {
        self.regress(vm, roots, left, prefer, deferred, None)
    }

    pub(crate) fn advances_turns(&self, id: usize) -> bool {
        self.timers
            .iter()
            .any(|(command, timer)| *command == Some(id) && timer.unit)
    }

    fn regress(
        &self,
        vm: &Vm,
        roots: &[&Leaf],
        left: usize,
        prefer: bool,
        deferred: &mut bool,
        via: Option<&Leaf>,
    ) -> Vec<usize> {
        let view = View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        let mut due = vec![];
        let mut limits = vec![];
        for (window, safe) in self.protections.due(&self.timers, &view) {
            match safe {
                Some(guard) if self.producers.contains_key(guard) && !guard.holds(&view) => {
                    due.push((window, guard));
                }
                None if prefer => {
                    limits.push(window);
                    *deferred = true;
                }
                _ => {}
            }
        }
        let mut queue = VecDeque::new();
        let urgency = |w: &Window| w.ticks.saturating_sub(1) + w.scans;
        if let Some(limit) = due.iter().map(|(w, _)| urgency(w)).min() {
            *deferred = true;
            for &(window, safe) in &due {
                if !prefer || urgency(&window) == limit {
                    let mut bounds = limits.clone();
                    bounds.push(window);
                    queue.push_back((safe, left, bounds));
                }
            }
        }
        if !prefer || queue.is_empty() {
            queue.extend(roots.iter().map(|&leaf| (leaf, left, limits.clone())));
        }
        let reserve = |bounds: &[Window], id: usize| {
            let mut next = bounds.to_vec();
            next.iter_mut()
                .all(|w| w.reserve(&self.timers[w.timer].1, &self.commands[id]))
                .then_some(next)
        };
        let mut visited = HashMap::<&Leaf, Vec<Vec<Window>>>::new();
        let mut commands = BTreeSet::new();
        let mut clock = BTreeSet::new();
        while let Some((fact, remaining, bounds)) = queue.pop_front() {
            let seen = visited.entry(fact).or_default();
            if fact.holds(&view)
                || seen.iter().any(|old| {
                    old.len() == bounds.len() && old.iter().zip(&bounds).all(|(a, b)| a.covers(b))
                })
            {
                continue;
            }
            seen.push(bounds.clone());
            if let Some(guards) = self.protections.guards.get(fact) {
                let mut missing = false;
                for guard in guards {
                    if !guard.holds(&view) {
                        missing = true;
                        if remaining > 1 {
                            queue.push_back((guard, remaining - 1, bounds.clone()));
                        }
                    }
                }
                if missing && prefer {
                    *deferred = true;
                    continue;
                }
            }
            for (id, timer) in &self.timers {
                let Some(id) = id else {
                    continue;
                };
                if matches!(fact, Leaf::Here(_))
                    && timer
                        .windows(vm.memory())
                        .any(|(callback, _)| self.world.carried_toward(vm.memory(), callback, fact))
                    && reserve(&bounds, *id).is_some()
                {
                    return vec![*id];
                }
                for guard in timer.pending(vm.memory(), fact) {
                    let Some(next) = reserve(&bounds, *id) else {
                        continue;
                    };
                    if let Some(condition) = guard
                        && !condition.holds(&view)
                    {
                        if remaining > 1 {
                            queue.push_back((condition, remaining - 1, next));
                        }
                        continue;
                    }
                    if prefer
                        && !due.iter().all(|&(mut w, _)| {
                            w.scans -= 1;
                            w.reserve(&self.timers[w.timer].1, &self.commands[*id])
                        })
                    {
                        continue;
                    }
                    if prefer && commands.is_empty() && !timer.unit {
                        *deferred = true;
                        return vec![*id];
                    }
                    clock.insert(*id);
                }
            }
            let required = via.filter(|_| roots.contains(&fact));
            // An explicit transfer can target a recipient that rejects ordinary insertion.
            if prefer
                && required.is_none()
                && matches!(fact, Leaf::Parent(_, p) if *p != 0)
                && let Some(writers) = self.producers.get(fact)
                && let Some(writer) = writers.iter().map(|&i| &self.writers[i]).find(|w| {
                    w.guards.iter().all(|g| g.holds(&view)) && reserve(&bounds, w.command).is_some()
                })
            {
                *deferred = true;
                return vec![writer.command];
            }
            if required.is_none() {
                let setup = self
                    .protections
                    .approach(vm, fact)
                    .map(|guard| (guard, remaining.saturating_sub(1)));
                let requests = setup.into_iter().chain([(fact, remaining)]);
                for route in
                    requests.flat_map(|(target, left)| self.world.routes(vm.memory(), target, left))
                {
                    if let Some(&first) = route.first()
                        && route
                            .iter()
                            .rev()
                            .try_fold(bounds.clone(), |b, &id| reserve(&b, id))
                            .is_some()
                    {
                        if prefer && commands.is_empty() {
                            *deferred = true;
                            return vec![first];
                        }
                        commands.insert(first);
                    }
                }
            }
            let Some(writers) = self.producers.get(fact) else {
                continue;
            };
            let mut alternatives = std::collections::HashSet::new();
            for &id in writers {
                let writer = &self.writers[id];
                if required.is_some_and(|g| !writer.guards.contains(g)) {
                    continue;
                }
                let Some(next) = reserve(&bounds, writer.command) else {
                    continue;
                };
                let mut ready = true;
                for guard in &writer.guards {
                    if !guard.holds(&view) {
                        ready = false;
                        if remaining > 1 {
                            queue.push_back((guard, remaining - 1, next.clone()));
                        }
                    }
                }
                if ready {
                    if prefer && !alternatives.insert(&writer.guards) {
                        *deferred = true;
                        continue;
                    }
                    commands.insert(writer.command);
                }
            }
        }
        if prefer && !commands.is_empty() {
            *deferred |= !clock.is_empty();
        } else {
            commands.extend(clock);
        }
        commands.into_iter().collect()
    }
}

fn roots<'a>(test: &'a Test, facts: &mut Vec<&'a Leaf>) -> Result<()> {
    match test {
        Test::Leaf(leaf, _) => {
            persistent(leaf)?;
            facts.push(leaf);
        }
        Test::All(items) | Test::Any(items) => {
            for item in items {
                roots(item, facts)?;
            }
        }
        Test::Not(_) => bail!("use an explicit complementary atom for a planning goal"),
    }
    Ok(())
}

pub(crate) fn solve(
    story: &[u8],
    model: &str,
    goal: &str,
    depth: usize,
    seed: u32,
    mut budget: usize,
) -> Result<Vec<String>> {
    let mut spec = Spec::load(goal, story, Some(seed))?;
    spec.forbid_death();
    let mut probe = goal::boot(story, seed)?;
    let index = Index::ground(serde_json::from_str(model)?, &mut probe, &spec, false)?;
    goal::search_phases(
        story,
        &spec,
        depth,
        &mut vec![],
        |vm, start, test, goal, left| {
            let mut facts = vec![];
            roots(test, &mut facts)?;
            // Moving to retrieve cargo can invalidate an actor's final location.
            facts.sort_by_key(|fact| index.world.arrival(fact));
            let search = Search {
                game: &vm.game,
                seed,
                goal,
                policy: Policy::Exact,
                commands: &index.commands,
                states: budget.saturating_add(1),
                budget,
            };
            let mut work = Work::default();
            let mut deferred = false;
            let mut run = |prefer, work: &mut Work, deferred: &mut bool| {
                search.route_with(start.clone(), left, work, |state, remaining| {
                    probe.restore(state);
                    index.candidates(&probe, &facts, remaining, prefer, deferred)
                })
            };
            let mut route = run(true, &mut work, &mut deferred)?;
            if route.is_none() && deferred && work.executed < budget {
                route = run(false, &mut work, &mut deferred)?;
            }
            budget -= work.executed;
            route.context(if budget == 0 {
                "planning command budget exhausted"
            } else {
                "no route through modeled commands within depth"
            })
        },
    )
}

#[cfg(test)]
mod tests;

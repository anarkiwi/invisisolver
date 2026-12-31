//! Partial-order scheduling. Only the oracle and VM can reject a branch.
use super::super::compare::mandatory;
use super::*;

type Facts = BTreeSet<Leaf>;
type Requirements = BTreeMap<(Leaf, Option<Leaf>), Facts>;

#[derive(Default)]
struct Support {
    unload: BTreeSet<u16>,
    missing: Facts,
    protected: Facts,
    guards: Facts,
}

impl Support {
    fn evaluate(
        p: &Predicate,
        neg: bool,
        view: &View,
        via: Option<&Leaf>,
        requirements: &Requirements,
    ) -> Self {
        match p {
            Predicate::Not(item) => Self::evaluate(item, !neg, view, via, requirements),
            Predicate::All(items) | Predicate::Any(items) => {
                let all = matches!(p, Predicate::All(_)) != neg;
                let satisfied = !all && p.holds(view) != neg;
                items
                    .iter()
                    .filter(|part| !satisfied || part.holds(view) != neg)
                    .map(|item| Self::evaluate(item, neg, view, via, requirements))
                    .reduce(|mut a, b| {
                        a.missing.extend(b.missing);
                        a.unload.extend(b.unload);
                        if all {
                            a.protected.extend(b.protected);
                            a.guards.extend(b.guards);
                        } else {
                            a.protected.retain(|v| b.protected.contains(v));
                            a.guards.retain(|v| b.guards.contains(v));
                        }
                        a
                    })
                    .unwrap_or_default()
            }
            Predicate::Contents(holder, op, value) => {
                let mut result = Self::default();
                let op = if neg { complement(*op) } else { *op };
                let count = (1..=view.vm.game.objects())
                    .filter(|&id| crate::objects::parent(view.vm.memory(), id) == *holder)
                    .count() as i16;
                if !op.holds(count, *value) && (0..count).any(|n| op.holds(n, *value)) {
                    result.unload.insert(*holder);
                }
                result
            }
            _ => {
                let mut leaves = vec![];
                targets(p, neg, &mut leaves);
                let mut result = Self::default();
                for leaf in leaves {
                    if p.holds(view) != neg {
                        if leaf.holds(view) {
                            result.protected.insert(leaf);
                        }
                    } else {
                        if let Some(deps) = requirements.get(&(leaf.clone(), via.cloned())) {
                            result.guards.extend(deps.iter().cloned());
                            result
                                .protected
                                .extend(deps.iter().filter(|g| g.holds(view)).cloned());
                        }
                        result.missing.insert(leaf);
                    }
                }
                result
            }
        }
    }
}

pub(super) struct Scheduler<'a> {
    pub(super) monitor: &'a Monitor<'a>,
    pub(super) goals: &'a Goals,
    pub(super) index: &'a Index,
    required: Vec<usize>,
    pub(super) requirements: Requirements,
}

#[derive(Default)]
pub(super) struct Schedule {
    pub(super) jobs: BTreeMap<Job, Vec<usize>>,
    ranks: BTreeMap<usize, Rank>,
    pub(super) borrowers: BTreeSet<Job>,
    pub(super) conflicts: BTreeSet<(Job, Job, Leaf)>,
    pub(super) threats: BTreeMap<usize, Facts>,
}

#[derive(PartialOrd, Ord, PartialEq, Eq, Copy, Clone, Debug)]
struct Rank {
    deadline: usize,
    damage: usize,
    conflicts: usize,
    shared: Reverse<usize>,
    distance: usize,
}

impl Schedule {
    pub(super) fn order(
        &self,
        work: Vec<usize>,
        advance: Vec<usize>,
        prep: &[usize],
        recovery: &BTreeSet<usize>,
        continuation: Option<usize>,
    ) -> Vec<(bool, Vec<usize>)> {
        let mut groups = BTreeMap::<bool, Vec<usize>>::new();
        let only_clock = work.is_empty();
        let safe = work.iter().any(|id| {
            self.ranks
                .get(id)
                .is_none_or(|r| r.damage == 0 && r.conflicts == 0)
        });
        for (productive, ids) in [(true, work), (only_clock, advance)] {
            for id in ids {
                let delayed = self.ranks.get(&id).is_some_and(|r| {
                    r.deadline == usize::MAX
                        && ((safe && r.conflicts > 0)
                            || (!recovery.is_empty() && !recovery.contains(&id)))
                });
                groups
                    .entry(productive && (!delayed || prep.contains(&id)))
                    .or_default()
                    .push(id);
            }
        }
        for ids in groups.values_mut() {
            ids.sort_by_key(|id| {
                (
                    self.ranks.get(id).map_or(usize::MAX, |r| r.deadline),
                    !prep.contains(id),
                    self.ranks.get(id).copied(),
                    Some(*id) != continuation,
                )
            });
        }
        groups.into_iter().collect()
    }
}

impl<'a> Scheduler<'a> {
    pub(super) fn new(m: &'a Monitor<'a>, goals: &'a Goals, index: &'a Index) -> Self {
        let mut closure = BTreeMap::new();
        for &i in &m.order {
            let step = &m.model.milestones[i];
            if let Some(after) = &step.after {
                closure.insert(step.id.as_str(), mandatory(after, &closure));
            }
        }
        let required = mandatory(&m.model.require, &closure);
        let required = m
            .order
            .iter()
            .copied()
            .filter(|&i| required.contains(m.model.milestones[i].id.as_str()))
            .collect();
        let mut requirements = Requirements::new();
        let mut add = |facts: &[Leaf], via: Option<&Leaf>| {
            for f in facts {
                requirements
                    .entry((f.clone(), via.cloned()))
                    .or_insert_with(|| index.requirements(f, via));
            }
        };
        for facts in goals
            .steps
            .iter()
            .chain(&goals.preparation)
            .chain(&goals.responses)
            .chain([&goals.win])
        {
            add(facts, None);
        }
        for (&i, machine) in &m.machines {
            for (j, state) in machine.states.iter().enumerate() {
                add(
                    goals.targets.get(&(i, j)).unwrap_or(&goals.steps[i]),
                    state.via.as_ref(),
                );
            }
        }
        Self {
            monitor: m,
            goals,
            index,
            required,
            requirements,
        }
    }

    fn task(&self, job: Job, h: &History, view: &View, n: usize) -> (Support, usize) {
        let m = self.monitor;
        let (predicate, via, until, keep) = match job {
            Job::Win => (&m.win, None, None, None),
            Job::Response(i) => {
                let r = &h.rules[i];
                (
                    &r.ensure,
                    None,
                    r.start
                        .zip(r.spec.within)
                        .map(|(start, k)| start.saturating_add(k)),
                    r.keep.as_ref(),
                )
            }
            Job::Step(i) => {
                if let Some(Some(c)) = h.cursors.get(&i) {
                    let step = &m.machines[&i].states[c.state];
                    (
                        step.target.as_ref().unwrap_or(&m.tests[i]),
                        step.via.as_ref(),
                        step.within.map(|k| c.entered.saturating_add(k)),
                        step.keep.as_ref(),
                    )
                } else {
                    (&m.tests[i], None, None, None)
                }
            }
        };
        let clock = match job {
            Job::Win => None,
            Job::Response(i) => h.rules[i].clock,
            Job::Step(i) => h.cursors.get(&i).copied().flatten().and_then(|c| c.clock),
        };
        let mut support = if let Job::Step(i) = job
            && self.goals.preparing(i, h)
        {
            Support::evaluate(
                m.before[i].as_ref().unwrap(),
                false,
                view,
                None,
                &self.requirements,
            )
        } else {
            Support::evaluate(predicate, false, view, via, &self.requirements)
        };
        if let Some(keep) = keep {
            support
                .protected
                .extend(Support::evaluate(keep, false, view, None, &self.requirements).protected);
        }
        (
            support,
            until
                .map_or(usize::MAX, |end| end.saturating_sub(n))
                .min(clock.map_or(usize::MAX, |c| usize::from(c.remaining))),
        )
    }

    fn spent_tools(&self, mem: &[u8], h: &History, who: u16) -> Vec<usize> {
        let steps = &self.monitor.model.milestones;
        let mut spent = BTreeSet::new();
        let mut retain = BTreeSet::new();
        let mut record = |fact: &Leaf, done: bool| {
            if let Leaf::Parent(item, dest) = *fact {
                if !done {
                    retain.insert(item);
                    retain.insert(dest);
                } else if dest == who {
                    spent.insert(item);
                }
            } else if !done
                && let Leaf::Here(item) | Leaf::Flag(item, ..) | Leaf::Property(item, ..) = *fact
            {
                retain.insert(item);
            }
        };
        for (&(i, _), facts) in &self.goals.targets {
            for fact in facts {
                record(fact, h.current(&steps[i].id));
            }
        }
        for (i, step) in steps.iter().enumerate() {
            if !h.current(&step.id) || step.live == Some(true) {
                for fact in self.goals.steps[i].iter().chain(&self.goals.preparation[i]) {
                    record(fact, false);
                }
                if let Some(machine) = self.monitor.machines.get(&i) {
                    for state in &machine.states {
                        if let Some(keep) = &state.keep {
                            let mut facts = vec![];
                            targets(keep, false, &mut facts);
                            for fact in &facts {
                                record(fact, false);
                            }
                        }
                        if let Some(fact) = &state.via {
                            record(fact, false);
                        }
                    }
                }
            }
        }
        for fact in self
            .goals
            .win
            .iter()
            .chain(self.goals.responses.iter().flatten())
        {
            record(fact, false);
        }
        let limit = crate::objects::count(mem);
        for mut item in retain {
            for _ in 0..limit {
                if item == 0 || item == who {
                    break;
                }
                spent.remove(&item);
                item = crate::objects::parent(mem, item);
            }
        }
        self.index
            .world
            .releases(mem, who)
            .into_iter()
            .filter_map(|(item, id)| spent.contains(&item).then_some(id))
            .collect()
    }

    pub(super) fn rank(
        &self,
        view: &View,
        h: &History,
        ready: &[Job],
        left: usize,
        n: usize,
        missed: Option<(usize, u16)>,
    ) -> Schedule {
        let vm = view.vm;
        let mut schedule = Schedule::default();
        let mut tasks = BTreeMap::new();
        for &job in ready {
            tasks.insert(job, self.task(job, h, view, n));
        }
        let steps = &self.monitor.model.milestones;
        let mut needed = BTreeSet::new();
        for &i in &self.required {
            if !h.current(&steps[i].id) {
                let job = Job::Step(i);
                needed.insert(job);
                tasks
                    .entry(job)
                    .or_insert_with(|| self.task(job, h, view, n));
            }
        }
        needed.extend(
            ready
                .iter()
                .copied()
                .filter(|job| !matches!(job, Job::Step(_))),
        );
        // Routing can reestablish location prerequisites.
        let location = |leaf: &Leaf| {
            matches!(leaf, Leaf::Room(_) | Leaf::Here(_))
                || (vm.game.version() == 3 && matches!(leaf, Leaf::Global(0, ..)))
        };
        let protected = needed
            .iter()
            .flat_map(|j| {
                tasks[j]
                    .0
                    .protected
                    .iter()
                    .filter(|f| !location(f))
                    .cloned()
            })
            .collect();
        let mut loans = BTreeMap::<u16, BTreeSet<Job>>::new();
        if !h.live_missing.is_empty() {
            for (&(i, _), facts) in &self.goals.targets {
                if !matches!(h.cursors.get(&i), Some(Some(_))) {
                    continue;
                }
                for fact in facts {
                    if let Leaf::Parent(item, _) = *fact
                        && fact.holds(view)
                    {
                        loans.entry(item).or_default().insert(Job::Step(i));
                    }
                }
            }
        }
        let mut users = BTreeMap::<usize, BTreeSet<Job>>::new();
        let world = &self.index.world;
        let relief = missed
            .map(|(_, who)| self.spent_tools(vm.memory(), h, who))
            .unwrap_or_default();
        for &job in ready {
            let (task, deadline) = &tasks[&job];
            let (_, via) = self.goals.target(job, self.monitor, h);
            let mut candidates = BTreeSet::new();
            for fact in &task.missing {
                let one = std::slice::from_ref(fact);
                let ids = self.index.suggestions(vm, one, left, via);
                if ids.is_empty() {
                    continue;
                }
                let distance = self.index.distance(vm, one, left).unwrap_or(1);
                let conflicts = needed
                    .iter()
                    .filter(|&&other| {
                        if other == job {
                            return false;
                        }
                        let deps = &tasks[&other].0;
                        if let Job::Step(i) = job
                            && h.live_missing.contains(steps[i].id.as_str())
                            && let Leaf::Parent(item, _) = fact
                            && loans.get(item).is_some_and(|jobs| jobs.contains(&other))
                        {
                            schedule.borrowers.insert(other);
                            return true;
                        }
                        if !location(fact) && deps.guards.iter().any(|g| Index::conflicts(g, fact))
                        {
                            return true;
                        }
                        if let (Job::Step(i), Job::Step(j)) = (job, other) {
                            if world.boarding_goal(fact)
                                && steps[j].live == Some(true)
                                && ready.contains(&other)
                                && !self
                                    .index
                                    .protections
                                    .substitute(view)
                                    .is_some_and(|target| {
                                        deps.missing.iter().any(|f| Index::conflicts(f, target))
                                    })
                            {
                                return true;
                            }
                            return steps[i]
                                .strategy_after
                                .iter()
                                .flatten()
                                .any(|name| *name == steps[j].id)
                                && (world.boarding_goal(fact)
                                    || deps.missing.iter().any(|g| Index::conflicts(g, fact)));
                        }
                        false
                    })
                    .inspect(|&&other| {
                        schedule.conflicts.insert((job, other, fact.clone()));
                    })
                    .count();
                for id in ids {
                    candidates.insert(id);
                    users.entry(id).or_default().insert(job);
                    let rank = Rank {
                        deadline: *deadline,
                        damage: 0,
                        conflicts,
                        shared: Reverse(0),
                        distance,
                    };
                    schedule
                        .ranks
                        .entry(id)
                        .and_modify(|r| *r = (*r).min(rank))
                        .or_insert(rank);
                }
            }
            let mut drops = BTreeSet::new();
            for &holder in &task.unload {
                drops.extend(
                    world
                        .releases(vm.memory(), holder)
                        .into_iter()
                        .map(|(_, id)| id),
                );
            }
            if missed.is_some_and(|(id, _)| candidates.contains(&id)) {
                drops.extend(&relief);
            }
            for id in drops {
                candidates.insert(id);
                users.entry(id).or_default().insert(job);
                schedule.ranks.entry(id).or_insert(Rank {
                    deadline: *deadline,
                    damage: 0,
                    conflicts: 0,
                    shared: Reverse(0),
                    distance: 1,
                });
            }
            schedule.jobs.insert(job, candidates.into_iter().collect());
        }
        for (&id, r) in &mut schedule.ranks {
            let mut threats = self.index.threats(vm, id, &protected);
            threats.retain(|fact| {
                needed
                    .iter()
                    .any(|j| !users[&id].contains(j) && tasks[j].0.protected.contains(fact))
            });
            r.damage = threats.len();
            if !threats.is_empty() {
                schedule.threats.insert(id, threats);
            }
            r.shared = Reverse(users[&id].iter().filter(|j| needed.contains(j)).count());
        }
        if std::env::var_os("INVISISOLVER_TRACE").is_some() {
            for (&id, r) in &schedule.ranks {
                eprintln!(
                    "schedule {:?} {:?} {:?}",
                    self.index.commands[id], users[&id], r
                );
            }
        }
        schedule
    }
}

#[test]
fn recovering_an_achieved_target_defers_only_ordinary_work() {
    let mut schedule = Schedule::default();
    for id in 0..4 {
        schedule.ranks.insert(
            id,
            Rank {
                deadline: if id == 3 { 1 } else { usize::MAX },
                damage: 0,
                conflicts: 0,
                shared: Reverse(1),
                distance: 1,
            },
        );
    }
    let buckets = schedule.order(vec![0, 1, 2, 3], vec![], &[2], &BTreeSet::from([1]), None);
    assert_eq!(buckets, vec![(false, vec![0]), (true, vec![3, 2, 1])]);
}

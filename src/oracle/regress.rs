//! Learn guarded operators and regress a terminal observation to a partial order.
mod discover;
mod outcomes;
use super::{
    Outcome, State, Target, Vm, advance,
    ordering::{Effect, effects, reduce_edges},
    play, refine,
};
use crate::{actors::Actors, parent};
use anyhow::{Context, Result, ensure};
pub(crate) use discover::{discover, relocate};
use outcomes::Alternative;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, hash_map::Entry};
use std::time::Instant;

#[derive(Serialize, Deserialize, Debug)]
struct Rule {
    id: usize,
    cmd: String,
    locations: Vec<(u8, u8)>,
    changes: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outcomes: Vec<Alternative>,
    requires: Vec<usize>,
    goal: bool,
    duration: usize,
    arrival: Option<(u8, u8)>,
}
impl Rule {
    fn enabled(&self, s: &State) -> bool {
        self.locations
            .iter()
            .all(|&(id, room)| parent(&s.memory, id) == room)
            && self.changes.iter().all(|e| e.value(s) == e.before)
            && (self.outcomes.is_empty() || self.outcomes.iter().any(|alt| alt.enabled(s)))
    }
    fn applied(&self, out: &Outcome) -> bool {
        match out {
            Outcome::Hit => self.goal,
            Outcome::Next(s) => !self.goal && self.changes.iter().all(|e| e.value(s) == e.after),
            _ => false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Model {
    story: Vec<u8>,
    seed: u32,
    goal: String,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
struct Request {
    #[serde(flatten)]
    model: Model,
    trial_limit: Option<usize>,
    transition_cache_bytes: Option<usize>,
}

fn locations(actors: &Actors, s: &State, cmd: &str) -> Vec<(u8, u8)> {
    let who = cmd.split(',').next().unwrap();
    actors
        .actors
        .iter()
        .filter(|(_, n)| who.split_whitespace().any(|w| w == n))
        .map(|(id, _)| (*id, parent(&s.memory, *id)))
        .collect()
}

fn dependencies(rules: &mut [Rule], edges: &[Vec<usize>], actors: &Actors) {
    for (src, targets) in edges.iter().enumerate() {
        for &dst in targets {
            rules[dst].requires.push(src);
        }
    }
    // Protect a produced value until the actions depending on it have run.
    for (src, targets) in edges.iter().enumerate() {
        let (prefix, later) = rules.split_at_mut(src + 1);
        for change in &prefix[src].changes {
            if let Some(next) = later.iter_mut().find(|rule| {
                rule.changes.iter().any(|e| {
                    e.object == change.object
                        && e.field == change.field
                        && e.mask & change.mask != 0
                })
            }) {
                let end = next.id;
                next.requires
                    .extend(targets.iter().copied().filter(|&k| k < end));
            }
        }
    }
    // A departure consumes the current location of the actor or item carrier.
    for (actor, _) in &actors.actors {
        let mut visit = vec![];
        let mut departure = None;
        for (i, r) in rules.iter_mut().enumerate() {
            if r.locations.iter().any(|(a, _)| a == actor) {
                if let Some(id) = departure {
                    r.requires.push(id);
                }
                if r.changes.iter().any(|e| e.object == *actor && e.field == 4) {
                    r.requires.append(&mut visit);
                    departure = Some(i);
                } else {
                    visit.push(i);
                }
            }
        }
    }
    reduce_edges(rules.iter_mut().map(|r| &mut r.requires));
}

pub(super) fn learn(
    story: &[u8],
    target: &Target,
    spec: &str,
    states: &[State],
    commands: &[&str],
    seed: u32,
    fresh: impl Fn() -> Vm + Sync,
) -> Result<Value> {
    let start = Instant::now();
    let mut vm = fresh();
    let actors = Actors::parse(story, &vm)?;
    let mut rules = vec![];
    let mut ids = vec![None; commands.len()];
    for (i, &cmd) in commands.iter().enumerate() {
        if cmd == "wait" || cmd == "look" {
            continue;
        }
        let changes = match (
            states.get(i + 1),
            play(&mut vm, &states[i], "look", &target.goal, false)?,
        ) {
            (Some(s), Outcome::Next(c)) => effects(&states[i], s, &c)?,
            _ => vec![],
        };
        let mut loc = locations(&actors, &states[i], cmd);
        ensure!(!loc.is_empty(), "expected robot order {cmd}");
        for (id, _) in &actors.actors {
            if changes.iter().any(|e| e.field == 4 && e.before == *id)
                && !loc.iter().any(|(a, _)| a == id)
            {
                loc.push((*id, parent(&states[i].memory, *id)));
            }
        }
        let mut duration = 1;
        if cmd.contains(",go to ") {
            let actor = loc[0].0;
            for j in i + 1..states.len() - 1 {
                if parent(&states[j].memory, actor) == parent(&states[j + 1].memory, actor) {
                    break;
                }
                if locations(&actors, &states[j], commands[j])
                    .iter()
                    .any(|&(a, _)| a == actor)
                {
                    let Outcome::Next(tick) =
                        play(&mut vm, &states[j], "look", &target.goal, false)?
                    else {
                        break;
                    };
                    if parent(&tick.memory, actor) != parent(&states[j + 1].memory, actor) {
                        break;
                    }
                }
                duration += 1;
            }
        }
        let arrival = if duration > 1 {
            Some((loc[0].0, parent(&states[i + duration].memory, loc[0].0)))
        } else {
            None
        };
        ids[i] = Some(rules.len());
        rules.push(Rule {
            id: rules.len(),
            cmd: cmd.into(),
            locations: loc,
            duration,
            arrival,
            changes,
            outcomes: vec![],
            goal: i + 1 == commands.len(),
            requires: vec![],
        });
    }
    ensure!(
        rules.last().is_some_and(|r| r.goal),
        "expected terminal operator"
    );
    let edges: Vec<Vec<usize>> = ids
        .par_iter()
        .enumerate()
        .filter_map(|(i, id)| id.map(|_| i))
        .map_init(&fresh, |v, i| -> Result<_> {
            let mut s = states[i].clone();
            let mut broken = vec![];
            for j in i..commands.len() {
                let cmd = if i == j { "look" } else { commands[j] };
                let result = target.check(play(v, &s, cmd, &target.goal, false)?);
                if j != i
                    && let Some(k) = ids[j]
                {
                    let b = &rules[k];
                    if !b.enabled(&s) || !b.applied(&result) {
                        broken.push(k);
                    }
                }
                if let Outcome::Next(next) = result {
                    s = next
                } else {
                    break;
                }
            }
            Ok(broken)
        })
        .collect::<Result<_>>()?;
    dependencies(&mut rules, &edges, &actors);
    eprintln!(
        "learn {}/{} probes {:.1}/s",
        rules.len(),
        rules.len(),
        rules.len() as f64 / start.elapsed().as_secs_f64()
    );
    // Probe additional producers independently of the training route.
    let initial = &states[0];
    if let Outcome::Next(control) = play(&mut vm, initial, "look", &target.goal, false)? {
        for cmd in actors.actions(&initial.memory) {
            let Outcome::Next(next) = play(&mut vm, initial, &cmd, &target.goal, false)? else {
                continue;
            };
            let changes = effects(initial, &next, &control)?;
            if !changes.is_empty() && !rules.iter().any(|r| r.cmd == cmd && r.changes == changes) {
                rules.push(Rule {
                    id: rules.len(),
                    locations: locations(&actors, initial, &cmd),
                    cmd,
                    changes,
                    outcomes: vec![],
                    requires: vec![],
                    duration: 1,
                    arrival: None,
                    goal: false,
                });
            }
        }
    }
    rules.sort_by(|a, b| {
        (&a.cmd, &a.locations, &a.changes).cmp(&(&b.cmd, &b.locations, &b.changes))
    });
    let mut inverse = vec![0; rules.len()];
    for (i, r) in rules.iter_mut().enumerate() {
        inverse[r.id] = i;
        r.id = i;
    }
    for r in &mut rules {
        for id in &mut r.requires {
            *id = inverse[*id];
        }
        r.requires.sort_unstable();
    }
    Ok(serde_json::to_value(Model {
        story: refine::identity(story),
        seed,
        goal: spec.into(),
        rules,
    })?)
}

// Propagate longest remaining durations from the requested effects.
fn priorities(rules: &[Rule], roots: &[usize]) -> Result<Vec<usize>> {
    let mut consumers = vec![0; rules.len()];
    for (id, r) in rules.iter().enumerate() {
        ensure!(r.id == id && r.duration > 0, "invalid operator");
        for &k in &r.requires {
            ensure!(k < rules.len(), "unknown prerequisite");
            consumers[k] += 1;
        }
    }
    let mut costs = vec![0usize; rules.len()];
    for &root in roots {
        costs[root] = rules[root].duration;
    }
    let mut leaves: Vec<_> = (0..rules.len()).filter(|&i| consumers[i] == 0).collect();
    while let Some(i) = leaves.pop() {
        for &k in &rules[i].requires {
            if costs[i] > 0 {
                costs[k] = costs[k].max(
                    costs[i]
                        .checked_add(rules[k].duration)
                        .context("duration overflow")?,
                );
            }
            consumers[k] -= 1;
            if consumers[k] == 0 {
                leaves.push(k)
            }
        }
    }
    ensure!(consumers.iter().all(|&n| n == 0), "dependency cycle");
    Ok(costs)
}

fn roots(model: &Model, target: &Target, spec: &str, state: &State) -> Result<Vec<usize>> {
    if model.goal == spec {
        return Ok(model
            .rules
            .iter()
            .filter(|r| r.goal)
            .map(|r| r.id)
            .collect());
    }
    let rel = target.relations.as_ref().context("untrained goal")?;
    ensure!(rel.attributes.is_empty(), "expected parent goals");
    let mut roots = vec![];
    let mut depths = Vec::new();
    if model.goal.is_empty() {
        for r in &model.rules {
            let depth = match r.requires.as_slice() {
                [] => 1usize,
                [p] if *p < depths.len() => depths[*p] + 1,
                _ => anyhow::bail!("invalid exploration predecessor"),
            };
            depths.push(depth);
        }
    }
    for &(actor, room) in &rel.targets {
        if parent(&state.memory, actor) == room {
            continue;
        }
        let n = roots.len();
        for r in &model.rules {
            if r.arrival == Some((actor, room))
                || r.outcomes.iter().any(|alt| alt.produces(actor, room))
                || r.changes
                    .iter()
                    .any(|e| e.object == actor && e.field == 4 && e.after == room)
            {
                roots.push(r.id);
            }
        }
        ensure!(roots.len() > n, "no producer of parent({actor})={room}");
        if !depths.is_empty() {
            let best = (n..roots.len()).min_by_key(|&i| depths[roots[i]]).unwrap();
            roots.swap(n, best);
            roots.truncate(n + 1);
        }
    }
    Ok(roots)
}

pub(super) fn solve(
    story: &[u8],
    target: &Target,
    spec: &str,
    script: &str,
    seed: u32,
    vm: &mut Vm,
) -> Result<Value> {
    let Request {
        mut model,
        trial_limit,
        transition_cache_bytes,
    } = serde_json::from_str(script)?;
    ensure!(
        model.seed == seed && model.story == refine::identity(story),
        "incompatible model"
    );
    model.rules.sort_by_key(|r| r.id);
    let rules = &model.rules;
    let count = crate::World::read(story)?.objects.len() / 9;
    let valid = |id: u8| id != 0 && usize::from(id) <= count;
    for (id, r) in rules.iter().enumerate() {
        ensure!(
            id == r.id
                && r.locations.iter().all(|&(a, _)| valid(a))
                && r.changes.iter().all(|e| valid(e.object) && e.field <= 4)
                && r.outcomes.iter().all(|alt| alt.valid(count))
                && r.arrival.is_none_or(|(a, b)| valid(a) && valid(b)),
            "invalid rule {id}"
        );
    }
    let initial = target.check(advance(vm, &target.goal, false)?);
    if initial == Outcome::Hit {
        return Ok(json!({"commands":[],"trials":0,"cache_hits":0,"vm_calls":0}));
    }
    let Outcome::Next(state) = initial else {
        anyhow::bail!("missing prompt")
    };
    let roots = roots(&model, target, spec, &state)?;
    let costs = priorities(rules, &roots)?;
    let mut order: Vec<_> = (0..rules.len()).filter(|&i| costs[i] != 0).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(costs[i]));
    let mut planner = Planner {
        rules,
        target,
        order,
        done: vec![false; rules.len()],
        path: vec![],
        trials: 0,
        memo: Transitions::new(&state, transition_cache_bytes.unwrap_or(32 << 20)),
        trial_limit,
        deepest: 0,
        blocked: BTreeSet::new(),
        cutoff: false,
        start: Instant::now(),
    };
    for budget in 0.. {
        eprintln!("discrepancy {budget}");
        planner.cutoff = false;
        if planner.search(vm, &state, &[], budget)? {
            break;
        }
        if !planner.cutoff {
            return Err(planner.stopped("no schedule"));
        }
    }
    Ok(
        json!({"commands":planner.path,"trials":planner.trials,"seed":seed,
        "vm_calls":planner.trials-planner.memo.hits,"cache_hits":planner.memo.hits,
        "roots":roots,"relevant":planner.order,"rules":rules.len()}),
    )
}

#[derive(Clone)]
struct Trip {
    actor: u8,
    destination: u8,
    visited: [u64; 4],
}

impl Trip {
    fn record(&mut self, room: u8) -> bool {
        let word = &mut self.visited[usize::from(room / 64)];
        let mask = 1u64 << (room % 64);
        let fresh = (*word & mask) == 0;
        *word |= mask;
        fresh
    }
}

// A guarded command also depends on its rule's outcome predicates.
struct Transitions<'a> {
    table: HashMap<(State, &'a str, Option<usize>), Outcome>,
    limit: usize,
    hits: usize,
}

impl<'a> Transitions<'a> {
    fn new(state: &State, bytes: usize) -> Self {
        Self {
            table: HashMap::new(),
            limit: bytes / (2 * state.memory.len()),
            hits: 0,
        }
    }

    fn run(
        &mut self,
        state: &State,
        cmd: &'a str,
        guard: Option<usize>,
        execute: impl FnOnce() -> Result<Outcome>,
    ) -> Result<Outcome> {
        if self.limit == 0 {
            return execute();
        }
        let room = self.table.len() < self.limit;
        match self.table.entry((state.clone(), cmd, guard)) {
            Entry::Occupied(e) => {
                self.hits += 1;
                Ok(e.get().clone())
            }
            Entry::Vacant(e) => {
                let out = execute()?;
                if room {
                    e.insert(out.clone());
                }
                Ok(out)
            }
        }
    }
}

struct Planner<'a> {
    memo: Transitions<'a>,
    rules: &'a [Rule],
    target: &'a Target,
    order: Vec<usize>,
    done: Vec<bool>,
    path: Vec<&'a str>,
    trials: usize,
    trial_limit: Option<usize>,
    deepest: usize,
    blocked: BTreeSet<(usize, u8, usize, u8)>,
    cutoff: bool,
    start: Instant,
}

impl Planner<'_> {
    fn stopped(&self, reason: &'static str) -> anyhow::Error {
        eprintln!(
            "vm_calls {} cache_hits {}",
            self.trials - self.memo.hits,
            self.memo.hits
        );
        if !self.blocked.is_empty() {
            eprintln!("blocked {}", json!(self.blocked));
        }
        eprintln!("trials {} depth {}", self.trials, self.deepest);
        anyhow::anyhow!(reason)
    }

    fn search(&mut self, vm: &mut Vm, s: &State, travel: &[Trip], budget: usize) -> Result<bool> {
        if self.path.len() > self.deepest {
            self.deepest = self.path.len();
            self.blocked.clear();
        }
        let mut tried = false;
        for k in 0..self.order.len() + 2 {
            let id = self.order.get(k).copied();
            let cmd = if let Some(i) = id {
                let r = &self.rules[i];
                if self.done[i] || !r.requires.iter().all(|&j| self.done[j]) {
                    continue;
                }
                if !r.enabled(s) {
                    if self.trial_limit.is_some() && self.path.len() == self.deepest {
                        for e in &r.changes {
                            let mismatch = e.value(s) ^ e.before;
                            if mismatch != 0 {
                                self.blocked.insert((i, e.object, e.field, mismatch));
                            }
                        }
                    }
                    continue;
                }
                r.cmd.as_str()
            } else {
                if travel.is_empty() {
                    break;
                }
                if k == self.order.len() {
                    "wait"
                } else {
                    "look"
                }
            };
            if tried && budget == 0 {
                self.cutoff = true;
                break;
            }
            if self.trial_limit == Some(self.trials) {
                return Err(self.stopped("trial limit"));
            }
            self.trials += 1;
            if self.trials.is_power_of_two() {
                eprintln!(
                    "depth {} ({} operators) {} trials {:.1}/s",
                    self.deepest,
                    self.order.len(),
                    self.trials,
                    self.trials as f64 / self.start.elapsed().as_secs_f64()
                )
            }
            let guard = id.filter(|&i| !self.rules[i].outcomes.is_empty());
            let out = self.memo.run(s, cmd, guard, || {
                let out = if let Some(i) = guard {
                    outcomes::probe(vm, s, &self.rules[i], &self.target.goal)?
                } else {
                    play(vm, s, cmd, &self.target.goal, false)?
                };
                Ok(self.target.check(out))
            })?;

            if out == Outcome::Hit {
                self.path.push(cmd);
                return Ok(true);
            }
            if id.is_some_and(|i| !self.rules[i].applied(&out)) {
                continue;
            }
            let Outcome::Next(next) = out else { continue };
            let mut active = travel.to_vec();
            if !active
                .iter_mut()
                .all(|trip| trip.record(parent(&next.memory, trip.actor)))
            {
                continue;
            }
            // An enabled task at an intermediate stop loses its window on departure.
            if self.order.iter().any(|&k| {
                !self.done[k]
                    && Some(k) != id
                    && self.rules[k].requires.iter().all(|&p| self.done[p])
                    && self.rules[k].locations.iter().any(|&(actor, room)| {
                        travel
                            .iter()
                            .any(|trip| trip.actor == actor && room != trip.destination)
                            && parent(&s.memory, actor) == room
                    })
            }) {
                continue;
            }
            active.retain(|t| parent(&next.memory, t.actor) != t.destination);
            if let Some(i) = id {
                self.done[i] = true;
                if let Some((actor, destination)) = self.rules[i].arrival {
                    let mut trip = Trip {
                        actor,
                        destination,
                        visited: [0; 4],
                    };
                    trip.record(parent(&next.memory, actor));
                    active.push(trip);
                }
            }
            self.path.push(cmd);
            if self.search(vm, &next, &active, budget - usize::from(tried))? {
                return Ok(true);
            }
            tried = true;
            self.path.pop();
            if let Some(i) = id {
                self.done[i] = false;
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{Mode, report};

    fn learn_small(story: &[u8]) -> Result<Value> {
        report(
            story,
            "Dropped.",
            "sensa,go to sub supply room\nwait\nsensa,take ramp\nsensa,drop ramp",
            1,
            Mode::LearnActions,
        )
    }

    #[test]
    fn fresh_schedule_and_transfer() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let mut model = learn_small(&story)?;
        model["rules"].as_array_mut().unwrap().reverse();
        let solve = |goal| report(&story, goal, &model.to_string(), 1, Mode::Regress);
        let result = solve("Dropped.")?;
        assert_eq!(
            result["commands"],
            json!([
                "sensa,go to sub supply room",
                "wait",
                "sensa,take ramp",
                "sensa,drop ramp"
            ])
        );
        assert_eq!(result["relevant"].as_array().unwrap().len(), 3);
        let other = solve("in=Poet:Weather Monitors")?;
        assert_eq!(other["commands"], json!(["poet,w"]));
        assert_eq!(solve("in=Poet:Central Chamber")?["commands"], json!([]));
        assert!(solve("in=camera:Poet").is_err());
        assert!(solve("Some other ending").is_err());
        Ok(())
    }

    #[test]
    fn transition_reuse_preserves_discrepancy_and_budget() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let goal = "Closed.";
        let rules = ["north", "open mailbox", "close mailbox", "close mailbox"]
            .into_iter()
            .enumerate()
            .map(|(i, cmd)| {
                json!({"id":i,"cmd":cmd,"changes":[],"goal":i>=2,"duration":1,
                "locations":if i<2 {vec![[44,64]]} else {vec![]},
                "requires":i.checked_sub(2).into_iter().collect::<Vec<_>>() })
            })
            .collect::<Vec<_>>();
        let model = json!({"story":refine::identity(&story),"seed":1,"goal":goal,"rules":rules});
        let solve = |m: &Value| report(&story, goal, &m.to_string(), 1, Mode::Regress);
        let cached = solve(&model)?;
        assert_eq!(cached["commands"], json!(["open mailbox", "close mailbox"]));
        assert!(cached["cache_hits"].as_u64().unwrap() > 0);
        let trials = cached["trials"].as_u64().unwrap();
        assert_eq!(
            cached["vm_calls"].as_u64().unwrap() + cached["cache_hits"].as_u64().unwrap(),
            trials
        );
        for bytes in [
            0,
            2 * usize::from(u16::from_be_bytes([story[14], story[15]])),
            32 << 20,
        ] {
            let mut request = model.clone();
            request["transition_cache_bytes"] = json!(bytes);
            let result = solve(&request)?;
            assert_eq!(result["trials"], trials);
            assert_eq!(result["commands"], cached["commands"]);
            assert_eq!(result["cache_hits"] == 0, bytes == 0);
            request["trial_limit"] = json!(trials - 1);
            assert_eq!(solve(&request).unwrap_err().to_string(), "trial limit");
        }
        Ok(())
    }

    #[test]
    fn memo_distinguishes_guards_and_prompts() -> Result<()> {
        let mut vm = crate::machine(&std::fs::read("target/puzzle.z3")?, 1);
        let goal = crate::Goal::Pc(usize::MAX);
        let Outcome::Next(root) = advance(&mut vm, &goal, false)? else {
            panic!()
        };
        let Outcome::Next(next) = play(&mut vm, &root, "start", &goal, false)? else {
            panic!()
        };
        let mut cache = Transitions::new(&root, usize::MAX);
        for (state, guard) in [
            (&root, None),
            (&root, Some(0)),
            (&root, Some(1)),
            (&next, None),
        ] {
            assert_eq!(
                cache.run(state, "look", guard, || Ok(Outcome::End))?,
                Outcome::End
            );
        }
        assert_eq!(cache.hits, 0);
        assert_eq!(
            cache.run(&root, "look", Some(1), || panic!())?,
            Outcome::End
        );
        Ok(())
    }

    #[test]
    fn trial_limit_bounds_total_search() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let mut model = learn_small(&story)?;
        let solve = |m: &Value| report(&story, "Dropped.", &m.to_string(), 1, Mode::Regress);
        let unlimited = solve(&model)?;
        let trials = unlimited["trials"].as_u64().unwrap();
        model["trial_limit"] = json!(trials);
        assert_eq!(solve(&model)?, unlimited);
        for limit in [0, trials - 1] {
            model["trial_limit"] = json!(limit);
            assert_eq!(solve(&model).unwrap_err().to_string(), "trial limit");
        }
        model["trial_limit"] = json!(0);
        let hit = report(
            &story,
            "in=Poet:Central Chamber",
            &model.to_string(),
            1,
            Mode::Regress,
        )?;
        assert_eq!(hit["trials"], 0);
        model["rules"] = json!([]);
        assert_eq!(solve(&model).unwrap_err().to_string(), "no schedule");
        Ok(())
    }

    #[test]
    fn reject_corrupt_or_mismatched_model() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let mut model = learn_small(&story)?;
        let solve =
            |m: &Value, seed| report(&story, "Dropped.", &m.to_string(), seed, Mode::Regress);
        assert!(solve(&model, 2).is_err());
        model["rules"][0]["requires"] = json!([0]);
        assert!(solve(&model, 1).unwrap_err().to_string().contains("cycle"));
        model["rules"][0]["locations"] = json!([[0, 1]]);
        assert!(solve(&model, 1).is_err());
        Ok(())
    }
}

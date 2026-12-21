//! Infer action constraints by intervention, then search from a fresh VM prompt.
use super::{Outcome, State, Target, Vm, World, play};
use crate::{actors::Actors, entry, parent};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Effect {
    pub(super) object: u8,
    pub(super) field: usize,
    pub(super) mask: u8,
    pub(super) before: u8,
    pub(super) after: u8,
}

impl Effect {
    pub(super) fn value(&self, s: &State) -> u8 {
        s.memory[entry(&s.memory, self.object) + self.field] & self.mask
    }
}

struct Action<'a> {
    cmd: &'a str,
    actors: Vec<(u8, u8)>,
    effects: Vec<Effect>,
    slots: Vec<usize>,
    requires: Vec<usize>,
}

impl Action<'_> {
    fn at(&self, state: &State) -> bool {
        self.actors
            .iter()
            .all(|&(actor, room)| parent(&state.memory, actor) == room)
    }
    fn enabled(&self, s: &State) -> bool {
        self.at(s) && self.effects.iter().all(|e| e.value(s) == e.before)
    }
    fn applied(&self, s: &State) -> bool {
        self.effects.iter().all(|e| e.value(s) == e.after)
    }
}

pub(super) fn effects(before: &State, after: &State, control: &State) -> Result<Vec<Effect>> {
    let count = World::read(&before.memory)?.objects.len() / 9;
    Ok(object_effects(before, after, control, 1..=count as u8))
}

pub(super) fn object_effects(
    before: &State,
    after: &State,
    control: &State,
    objects: impl IntoIterator<Item = u8>,
) -> Vec<Effect> {
    let mut result = vec![];
    for object in objects {
        for field in 0..=4 {
            let p = entry(&before.memory, object) + field;
            let [x, y, z] = [before, after, control].map(|s| s.memory[p]);
            let mask = if field == 4 {
                if x == y || z == y {
                    continue;
                }
                u8::MAX
            } else {
                (x ^ y) & (y ^ z)
            };
            if mask != 0 {
                result.push(Effect {
                    object,
                    field,
                    mask,
                    before: x & mask,
                    after: y & mask,
                });
            }
        }
    }
    result
}

// A subset determines the next free slot. Only the static relaxation can
// merge these prefixes: the VM may retain order-dependent state.
#[derive(Default)]
struct Domain {
    count: u128,
    choices: Vec<usize>,
}

type Domains = HashMap<Vec<bool>, Domain>;

fn compile(
    actions: &[Action<'_>],
    slots: &[usize],
    used: &mut [bool],
    table: &mut Domains,
) -> Result<u128> {
    let Some((&i, rest)) = slots.split_first() else {
        return Ok(1);
    };
    if let Some(domain) = table.get(used) {
        return Ok(domain.count);
    }
    let mut domain = Domain::default();
    if actions
        .iter()
        .zip(used.iter())
        .all(|(a, &done)| done || a.slots.last().is_some_and(|&end| end >= i))
    {
        for (id, a) in actions.iter().enumerate() {
            if used[id] || !a.slots.contains(&i) || !a.requires.iter().all(|&p| used[p]) {
                continue;
            }
            used[id] = true;
            let count = compile(actions, rest, used, table)?;
            used[id] = false;
            if count != 0 {
                domain.count = domain
                    .count
                    .checked_add(count)
                    .context("schedule count overflow")?;
                domain.choices.push(id);
            }
        }
        domain
            .choices
            .sort_by_key(|&id| (actions[id].slots.last(), actions[id].cmd));
    }
    let count = domain.count;
    table.insert(used.to_vec(), domain);
    Ok(count)
}

fn reduce(actions: &mut [Action<'_>]) {
    reduce_edges(actions.iter_mut().map(|a| &mut a.requires));
}

// Prerequisites must precede their consumers in the supplied order.
pub(super) fn reduce_edges<'a>(rows: impl Iterator<Item = &'a mut Vec<usize>>) {
    let mut ancestors: Vec<HashSet<usize>> = vec![];
    for row in rows {
        row.sort_unstable();
        row.dedup();
        let mut indirect = HashSet::new();
        for &id in row.iter() {
            indirect.extend(&ancestors[id]);
        }
        row.retain(|id| !indirect.contains(id));
        indirect.extend(row.iter());
        ancestors.push(indirect);
    }
}

struct Planner<'a> {
    table: Domains,
    actions: &'a [Action<'a>],
    target: &'a Target,
    order: Vec<Option<usize>>,
    used: Vec<bool>,
    fixed: Vec<Option<&'a str>>,
    start: Instant,
    trials: usize,
}

impl Planner<'_> {
    fn assign(&mut self, vm: &mut Vm, state: &State, i: usize) -> Result<bool> {
        let mut candidates = vec![];
        if self.fixed[i].is_some() {
            candidates.push(None);
        } else {
            for &id in &self.table[&self.used].choices {
                if self.actions[id].enabled(state) {
                    candidates.push(Some(id));
                }
            }
        }
        for choice in candidates {
            self.trials += 1;
            if self.trials.is_power_of_two() {
                eprintln!(
                    "order turn {}/{} {} trials {:.1}/s",
                    i + 1,
                    self.fixed.len(),
                    self.trials,
                    self.trials as f64 / self.start.elapsed().as_secs_f64()
                );
            }
            let cmd = choice
                .map(|id| self.actions[id].cmd)
                .or(self.fixed[i])
                .unwrap();
            self.order[i] = choice;
            match self
                .target
                .check(play(vm, state, cmd, &self.target.goal, false)?)
            {
                Outcome::Hit if i + 1 == self.fixed.len() => return Ok(true),
                Outcome::Next(next)
                    if i + 1 < self.fixed.len()
                        && choice.is_none_or(|id| self.actions[id].applied(&next)) =>
                {
                    if let Some(id) = choice {
                        self.used[id] = true;
                    }
                    if self.assign(vm, &next, i + 1)? {
                        return Ok(true);
                    }
                    if let Some(id) = choice {
                        self.used[id] = false;
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

pub(super) fn report(
    story: &[u8],
    target: &Target,
    states: &[State],
    commands: &[&str],
    seed: u32,
    fresh: impl Fn() -> Vm + Sync,
) -> Result<Value> {
    let start = Instant::now();
    let mut vm = fresh();
    let robots = Actors::parse(story, &vm)?;
    let mut actions = Vec::new();
    let mut slots = Vec::new();
    for (i, &cmd) in commands.iter().enumerate() {
        let Some((who, what)) = cmd.split_once(',') else {
            ensure!(cmd == "wait", "expected directed order at {}", i + 1);
            continue;
        };
        if what.trim().starts_with("go ") || robots.directions.values().any(|d| d == what.trim()) {
            continue;
        }
        let actors = robots
            .actors
            .iter()
            .filter(|(_, name)| who.split_whitespace().any(|w| w == name))
            .map(|(id, _)| (*id, parent(&states[i].memory, *id)))
            .collect::<Vec<_>>();
        ensure!(!actors.is_empty(), "unknown addressee {who}");
        let effects = if let (Some(next), Outcome::Next(control)) = (
            states.get(i + 1),
            target.check(play(&mut vm, &states[i], "look", &target.goal, false)?),
        ) {
            effects(&states[i], next, &control)?
        } else {
            vec![]
        };
        slots.push(i);
        actions.push(Action {
            cmd,
            actors,
            effects,
            slots: vec![],
            requires: vec![],
        });
    }
    let edges = actions
        .par_iter()
        .enumerate()
        .map_init(&fresh, |v, (id, _)| -> Result<Vec<usize>> {
            let mut missing = vec![];
            let mut state = states[slots[id]].clone();
            let mut k = id + 1;
            for (i, &cmd) in commands.iter().enumerate().skip(slots[id]) {
                let input = if i == slots[id] { "look" } else { cmd };
                let Outcome::Next(next) =
                    target.check(play(v, &state, input, &target.goal, false)?)
                else {
                    break;
                };
                if slots.get(k) == Some(&i) {
                    let b = &actions[k];
                    if !b.effects.is_empty() && (!b.enabled(&state) || !b.applied(&next)) {
                        missing.push(k);
                    }
                    k += 1;
                }
                state = next;
            }
            Ok(missing)
        })
        .collect::<Result<Vec<_>>>()?;
    for (from, targets) in edges.iter().enumerate() {
        for &to in targets {
            actions[to].requires.push(from);
        }
    }
    for a in &mut actions {
        a.slots = slots
            .iter()
            .copied()
            .filter(|&i| a.at(&states[i]))
            .collect();
    }
    eprintln!(
        "probed {}/{} actions {:.1}/s",
        actions.len(),
        actions.len(),
        actions.len() as f64 / start.elapsed().as_secs_f64()
    );
    let observed: usize = edges.iter().map(Vec::len).sum();
    reduce(&mut actions);
    let mut rows = Vec::new();
    for (id, a) in actions.iter().enumerate() {
        let mut changes = Vec::new();
        for e in &a.effects {
            changes.push(json!({
                "id":e.object,"name":vm.get_object_name(e.object.into()),
                "field":e.field,"mask":e.mask,"before":e.before,"after":e.after
            }));
        }
        rows.push(json!({
            "turn":slots[id]+1, "command":a.cmd, "effects":changes,
            "locations":a.actors,
            "slots":a.slots.iter().map(|i|i+1).collect::<Vec<_>>(),
            "requires":a.requires.iter().map(|&k|slots[k]+1).collect::<Vec<_>>()
        }));
    }
    let mut fixed: Vec<_> = commands.iter().copied().map(Some).collect();
    for &i in &slots {
        fixed[i] = None;
    }
    // Remove source positions from the planning input.
    let mut indexed: Vec<_> = actions.into_iter().enumerate().collect();
    indexed.sort_by_key(|(_, a)| a.cmd);
    let (source, mut actions): (Vec<_>, Vec<_>) = indexed.into_iter().unzip();
    let mut inverse = vec![0; actions.len()];
    for (id, &old) in source.iter().enumerate() {
        inverse[old] = id;
    }
    for a in &mut actions {
        for p in &mut a.requires {
            *p = inverse[*p];
        }
    }
    let mut table = Domains::new();
    let count = compile(
        &actions,
        &slots,
        &mut vec![false; actions.len()],
        &mut table,
    )?;
    let subsets = table.len();
    eprintln!("{count} candidate orders across {subsets} subsets");
    let mut planner = Planner {
        table,
        actions: &actions,
        target,
        order: vec![None; commands.len()],
        used: vec![false; actions.len()],
        fixed,
        start: Instant::now(),
        trials: 0,
    };
    ensure!(planner.assign(&mut vm, &states[0], 0)?, "no solution");
    let plan: Vec<_> = planner
        .order
        .iter()
        .enumerate()
        .map(|(i, id)| id.map(|k| actions[k].cmd).or(planner.fixed[i]).unwrap())
        .collect();

    for (i, choice) in planner.order.iter().enumerate() {
        if let Some(id) = choice {
            rows[source[*id]]["assigned"] = json!(i + 1);
        }
    }
    Ok(json!({
        "actions":rows,"seed":seed,"commands":plan,"trials":planner.trials,
        "observed_edges":observed,"subsets":subsets,"orders":count.to_string()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{Mode, report};

    #[test]
    fn pickup_enables_drop() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let script = "sensa,go to sub supply room\nwait\nsensa,take ramp\nsensa,drop ramp\nsensa,w";
        let data = report(&story, "Middle Supply Room", script, 1, Mode::Order)?;
        let actions = data["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[1]["requires"], json!([3]));
        assert_eq!(data["orders"], "1");
        let changed = |i: usize| {
            actions[i]["effects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["field"] == 4)
                .unwrap()
        };
        assert_eq!(changed(0)["id"], changed(1)["id"]);
        assert_eq!(changed(0)["before"], changed(1)["after"]);
        assert_eq!(changed(0)["after"], changed(1)["before"]);
        Ok(())
    }

    #[test]
    fn count_diamond_and_deadlines() -> Result<()> {
        let mut actions: Vec<_> = [vec![], vec![0], vec![0], vec![0, 1, 2]]
            .into_iter()
            .map(|requires| Action {
                cmd: "x",
                actors: vec![],
                effects: vec![],
                slots: vec![0, 1, 2, 3],
                requires,
            })
            .collect();
        reduce(&mut actions);
        assert_eq!(actions[3].requires, [1, 2]);
        let count =
            |a: &[Action<'_>]| compile(a, &[0, 1, 2, 3], &mut [false; 4], &mut Domains::new());
        assert_eq!(count(&actions)?, 2);
        actions[1].slots = vec![1];
        assert_eq!(count(&actions)?, 1);
        actions[2].slots = vec![1];
        assert_eq!(count(&actions)?, 0);
        Ok(())
    }
    #[test]
    fn reject_premature_goal() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let data = report(
            &story,
            "It hops and skips",
            "sensa,look\npoet,look",
            1,
            Mode::Order,
        )?;
        assert_eq!(data["orders"], "2");
        assert_eq!(data["commands"], json!(["sensa,look", "poet,look"]));
        assert_eq!(data["trials"], 3);
        Ok(())
    }
}

//! Contrast complete legal schedules with counterfactual one-turn transitions.
mod contrast;
mod graph;
mod minimize;
use super::{Outcome, State, Target, Vm, play};
use anyhow::Result;
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

struct Experiment<'a> {
    objects: std::ops::Range<usize>,
    globals: std::ops::Range<usize>,
    target: &'a Target,
    states: &'a [State],
    commands: &'a [&'a str],
}

#[derive(Clone, Copy)]
struct Swap(usize, usize);
impl Swap {
    fn index(self, i: usize) -> usize {
        if i == self.0 {
            self.1
        } else if i == self.1 {
            self.0
        } else {
            i
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Win = 0,
    Terminal = 1,
    Unfinished = 2,
}

struct Trial {
    swap: Swap,
    result: Verdict,
    turns: usize,
    retries: Vec<usize>,
    changes: Vec<Vec<(u16, u8)>>,
}

impl Experiment<'_> {
    fn tracked(&self, at: usize) -> bool {
        self.globals.contains(&at)
            || self.objects.contains(&at) && (at - self.objects.start) % 9 < 4
    }

    fn run(&self, vm: &mut Vm, swap: Swap) -> Result<(Trial, Vec<State>)> {
        let mut path = self.states[..=swap.0].to_vec();
        let mut trial = Trial {
            swap,
            result: Verdict::Unfinished,
            turns: self.states.len(),
            retries: vec![],
            changes: vec![],
        };
        for i in swap.0..self.states.len() {
            let before = &path[i];
            trial.result = match self.target.check(play(
                vm,
                before,
                self.commands[swap.index(i)],
                &self.target.goal,
                false,
            )?) {
                Outcome::Next(s) => {
                    trial.changes.push(self.delta(before, &s));
                    path.push(s);
                    continue;
                }
                Outcome::Hit => Verdict::Win,
                Outcome::End => Verdict::Terminal,
            };
            trial.turns = i + 1;
            break;
        }
        Ok((trial, path))
    }
}

fn progress(stage: &str, n: usize) -> impl Fn() + Sync + '_ {
    let start = Instant::now();
    let count = AtomicUsize::new(0);
    move || {
        let done = count.fetch_add(1, Ordering::Relaxed) + 1;
        if done == n || done.is_power_of_two() {
            eprintln!(
                "{stage} {done}/{n} {:.1} trials/s",
                done as f64 / start.elapsed().as_secs_f64()
            );
        }
    }
}

pub(super) fn report(
    target: &Target,
    states: &[State],
    commands: &[&str],
    seed: u32,
    fresh: impl Fn() -> Vm + Sync + Send,
) -> Result<Value> {
    let vm = fresh();
    let mem = &states[0].memory;
    let objects = crate::entry(mem, 1);
    let globals = vm.globals_base();
    let exp = Experiment {
        objects: objects..objects + crate::World::read(mem)?.objects.len(),
        globals: globals..(globals + 480).min(mem.len()),
        target,
        states,
        commands,
    };
    let n = commands.len();
    let swaps = (0..n)
        .flat_map(|i| {
            (i + 1..n)
                .filter(move |&j| commands[i] != commands[j])
                .map(move |j| Swap(i, j))
        })
        .collect::<Vec<_>>();
    let step = progress("schedules", swaps.len());
    let (trials, cases): (Vec<_>, Vec<_>) = swaps
        .into_par_iter()
        .map_init(&fresh, |vm, swap| -> Result<_> {
            let (mut trial, path) = exp.run(vm, swap)?;
            if trial.result == Verdict::Unfinished {
                for j in [swap.0, swap.1] {
                    if target.reaches(vm, &path[n], [commands[j]])? {
                        trial.retries.push(j + 1);
                    }
                }
            }
            let cause = if trial.result == Verdict::Win {
                None
            } else {
                Some(exp.explain(vm, swap, &path[..trial.turns])?)
            };
            step();
            Ok((trial, cause))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .unzip();
    let mut summary = BTreeMap::new();
    let rows = trials
        .iter()
        .map(|t| {
            *summary.entry(t.result).or_insert(0usize) += 1;
            json!([t.swap.0 + 1, t.swap.1 + 1, t.result, t.turns])
        })
        .collect::<Vec<_>>();
    let fields = cases
        .iter()
        .flatten()
        .flat_map(|c| c.fields.iter().copied())
        .collect::<BTreeSet<_>>();
    let retries = trials
        .iter()
        .flat_map(|t| t.retries.iter().map(|&j| [t.swap.0 + 1, t.swap.1 + 1, j]))
        .collect::<Vec<_>>();
    let graph = exp.graph(&trials, &fields, &vm)?;
    let chains = cases
        .into_iter()
        .map(|c| c.map(|c| c.chain))
        .collect::<Vec<_>>();
    Ok(
        json!({"seed":seed,"length":n,"outcomes":summary,"swaps":rows,"graph":graph,"chains":chains,"retries":retries}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{self, Mode};

    #[test]
    fn latch_order_and_timed_branch() -> Result<()> {
        let story = std::fs::read("target/timed.z3")?;
        let script = "red\nblue\nwait\nwait\nopen\nleft";
        let result = oracle::report(&story, "VICTORY", script, 1, Mode::Fuzz)?;
        assert_eq!(
            result["outcomes"],
            json!({"terminal":12,"unfinished":1,"win":1})
        );
        assert_eq!(result["swaps"][0], json!([1, 2, "win", 6]));
        assert_eq!(result["retries"], json!([[5, 6, 6]]));
        let graph = &result["graph"];
        let paths = graph["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 15);
        let fields = graph["fields"].as_array().unwrap();
        assert!(!fields.is_empty());
        for (swap, path) in result["swaps"].as_array().unwrap().iter().zip(&paths[1..]) {
            let mut commands = script.lines().collect::<Vec<_>>();
            commands.swap(
                swap[0].as_u64().unwrap() as usize - 1,
                swap[1].as_u64().unwrap() as usize - 1,
            );
            let mut vm = crate::machine(&story, 1);
            crate::frotz::configure(&mut vm, 1);
            let goal = crate::Goal::parse("VICTORY")?;
            let mut out = crate::advance(&mut vm, &goal, false)?;
            for (turn, node) in path.as_array().unwrap().iter().enumerate() {
                let id = node.as_u64().unwrap() as usize;
                match &out {
                    Outcome::Hit => assert_eq!(id, 0),
                    Outcome::End => assert_eq!(id, 1),
                    Outcome::Next(state) => {
                        let values = fields
                            .iter()
                            .map(|field| state.memory[field["address"].as_u64().unwrap() as usize])
                            .collect::<Vec<_>>();
                        assert_eq!(graph["nodes"][id], json!(values));
                        if let Some(cmd) = commands.get(turn) {
                            out = play(&mut vm, state, cmd, &goal, false)?;
                        }
                    }
                }
            }
        }
        assert_ne!(paths[0][1], paths[1][1]);
        assert_eq!(paths[0][2], paths[1][2]);
        assert_eq!(paths[1][6], 0);
        assert_eq!(paths[2][5], 1);
        assert_eq!(
            graph["edges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_u64().unwrap())
                    .sum::<u64>())
                .sum::<u64>(),
            paths
                .iter()
                .map(|p| p.as_array().unwrap().len() as u64 - 1)
                .sum::<u64>()
        );
        let contrast = &result["chains"][1][0];
        let ticks = crate::machine(&story, 1).globals_base() + 11;
        assert_eq!(contrast["bytes"], json!([[ticks, 2, 1]]));
        assert_eq!(contrast["turn"], 5);
        assert_eq!(contrast["restores"], true);
        let branch = &contrast["first_branch"];
        assert_eq!(branch["base"][0], branch["edited"][0]);
        assert_ne!(branch["base"][1], branch["edited"][1]);
        Ok(())
    }
}

//! Distinguishing prompt projections learned from successful suffix traces.
mod cover;

use super::{Outcome, State, Target, Vm, World, play};
use anyhow::{Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

const TRAIN: [&str; 2] = ["wait", "inventory"];

pub(crate) fn identity(story: &[u8]) -> Vec<u8> {
    [&story[2..4], &story[18..24], &story[28..30]].concat()
}

pub(crate) type Projection = BTreeMap<u16, Vec<usize>>;
pub(crate) fn load(story: &[u8], bytes: &[u8]) -> Result<Projection> {
    let v: Value = serde_json::from_slice(bytes)?;
    ensure!(
        v["story"] == json!(identity(story)),
        "story release, serial or checksum mismatch"
    );
    ensure!(
        v["refinement"]["unresolved"] == 0,
        "unresolved training conflicts"
    );
    Ok(serde_json::from_value(v["refinement"]["rooms"].clone())?)
}

pub(super) struct Data<'a> {
    pub states: Vec<State>,
    pub commands: &'a [&'a str],
    pub classes: Vec<Vec<usize>>,
    pub labels: Vec<Vec<usize>>,
}

fn difference<'a>(s: &'a State, t: &'a State) -> impl Iterator<Item = usize> + 'a {
    s.memory
        .iter()
        .zip(&t.memory)
        .enumerate()
        .filter_map(|(x, (a, b))| (a != b).then_some(x))
}

fn same(a: &State, b: &State, offsets: &[usize]) -> bool {
    offsets.iter().all(|&x| a.memory[x] == b.memory[x])
}

impl Data<'_> {
    fn accepts(&self, i: usize, j: usize) -> bool {
        self.labels[i].binary_search(&(j + 1)).is_ok()
    }

    fn live(
        &self,
        vm: &mut Vm,
        target: &Target,
        start: usize,
        suffix: usize,
    ) -> Result<Vec<usize>> {
        let mut state = self.states[start].clone();
        let mut touched = vec![false; state.memory.len()];
        let mut reads = Vec::new();
        for cmd in &self.commands[suffix..] {
            let mut paths = crate::graph::observe(vm, &state, cmd, &target.goal, false, true)?;
            let run = paths.pop().unwrap();
            for x in run.reads {
                if !std::mem::replace(&mut touched[x], true) {
                    reads.push(x);
                }
            }
            for (x, _) in run.writes {
                touched[x] = true;
            }
            match target.check(run.result) {
                Outcome::Next(s) => state = s,
                Outcome::Hit => return Ok(reads),
                Outcome::End => break,
            }
        }
        anyhow::bail!(
            "traced replay diverged at prompt {}, suffix {}",
            start + 1,
            suffix + 1
        )
    }

    fn examples(&self) -> BTreeMap<(usize, usize), Vec<usize>> {
        let mut examples = BTreeMap::new();
        for group in &self.classes {
            for (p, &i) in group.iter().enumerate() {
                for &j in &group[..p] {
                    if self.labels[i] == self.labels[j] {
                        continue;
                    }
                    let suffix = [i, j]
                        .into_iter()
                        .chain(group.iter().rev().copied())
                        .find(|&s| self.accepts(i, s) != self.accepts(j, s))
                        .unwrap();
                    let (yes, no) = if self.accepts(i, suffix) {
                        (i, j)
                    } else {
                        (j, i)
                    };
                    examples
                        .entry((yes, suffix))
                        .or_insert_with(Vec::new)
                        .push(no);
                }
            }
        }
        examples
    }

    fn augment(&mut self, target: &Target, fresh: impl Fn() -> Vm + Send + Sync) -> Result<()> {
        let trials = self
            .classes
            .iter()
            .enumerate()
            .flat_map(|(id, g)| g.iter().flat_map(move |&i| TRAIN.map(|cmd| (id, i, cmd))))
            .collect::<Vec<_>>();
        let extra = trials
            .into_par_iter()
            .map_init(fresh, |vm, (id, i, cmd)| -> Result<_> {
                let p = &self.states[i];
                if let Outcome::Next(s) = play(vm, p, cmd, &target.goal, false)? {
                    let a = World::read(&p.memory)?;
                    let b = World::read(&s.memory)?;
                    let group = &self.classes[id];
                    if a.room == b.room
                        && a.objects == b.objects
                        && !group.iter().any(|&j| self.states[j] == s)
                    {
                        let mut label = vec![];
                        for &j in group {
                            if target.reaches(vm, &s, self.commands[j..].iter().copied())? {
                                label.push(j + 1);
                            }
                        }
                        return Ok(Some((id, s, label)));
                    }
                }
                Ok(None)
            })
            .collect::<Result<Vec<_>>>()?;
        for (id, state, label) in extra.into_iter().flatten() {
            self.classes[id].push(self.states.len());
            self.states.push(state);
            self.labels.push(label);
        }
        Ok(())
    }

    pub(super) fn fit(
        mut self,
        target: &Target,
        fresh: impl Fn() -> Vm + Sync + Send,
        action: &str,
    ) -> Result<Value> {
        ensure!(
            !action.is_empty() && !TRAIN.contains(&action),
            "choose a validation command other than wait and inventory"
        );
        let start = Instant::now();
        self.augment(target, &fresh)?;
        let probes = self.commands.len() * TRAIN.len();
        eprintln!(
            "augmentation {probes}/{probes} {:.1} forks/s",
            probes as f64 / start.elapsed().as_secs_f64()
        );
        let mut history = Vec::new();
        loop {
            let (rooms, mut report) = self.learn(target, &fresh)?;
            let start = Instant::now();
            let before = self.states.len();
            let validation = self.test(target, &fresh, action, &rooms)?;
            let n = self.commands.len();
            eprintln!(
                "validation {n}/{n} {:.1} forks/s, {} new counterexample prompts",
                n as f64 / start.elapsed().as_secs_f64(),
                self.states.len() - before
            );
            let complete = before == self.states.len();
            history.push(validation);
            if complete {
                report["holdout"] = history.remove(0);
                report["rechecks"] = json!(history);
                return Ok(report);
            }
        }
    }

    fn learn(
        &self,
        target: &Target,
        fresh: impl Fn() -> Vm + Sync + Send,
    ) -> Result<(Projection, Value)> {
        let examples = self.examples();
        let total: usize = examples.values().map(Vec::len).sum();
        eprintln!(
            "refining {total} conflicting pairs from {} witnesses",
            examples.len()
        );
        let traces = examples
            .into_iter()
            .collect::<Vec<_>>()
            .into_par_iter()
            .map_init(&fresh, |vm, ((i, s), others)| -> Result<_> {
                let reads = self.live(vm, target, i, s)?;
                Ok((i, s, others, reads))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut unstable = vec![HashSet::new(); self.classes.len()];
        let mut group = vec![0; self.states.len()];
        for (id, rows) in self.classes.iter().enumerate() {
            let mut reps = HashMap::new();
            for &i in rows {
                if let Some(j) = reps.insert(&self.labels[i], i) {
                    unstable[id].extend(difference(&self.states[i], &self.states[j]));
                }
                group[i] = id;
            }
        }
        let mut by_room = BTreeMap::<u16, Vec<Vec<usize>>>::new();
        let mut missing = Vec::new();
        for (i, s, others, reads) in traces {
            let conflicts = by_room
                .entry(World::read(&self.states[i].memory)?.room)
                .or_default();
            let unstable = &unstable[group[i]];
            for j in others {
                let mut diff = reads
                    .iter()
                    .copied()
                    .filter(|&x| self.states[i].memory[x] != self.states[j].memory[x])
                    .collect::<Vec<_>>();
                if diff.is_empty() {
                    missing.push([i + 1, j + 1, s + 1]);
                    continue;
                }
                if diff.iter().any(|x| !unstable.contains(x)) {
                    diff.retain(|x| !unstable.contains(x));
                }
                conflicts.push(diff);
            }
        }
        let mut rooms = Projection::new();
        let mut evidence = Vec::new();
        for (room, conflicts) in by_room {
            let mut clauses = Vec::new();
            let mut offsets = Vec::new();
            let mut rounds = Vec::new();
            loop {
                let mut pending = HashSet::new();
                for row in &conflicts {
                    if row.iter().all(|x| !offsets.contains(x))
                        && row.iter().all(|x| !pending.contains(x))
                    {
                        pending.extend(row.iter().copied());
                        clauses.push(row.clone());
                    }
                }
                if pending.is_empty() {
                    break;
                }
                offsets = cover::minimum(&clauses)?;
                rounds.push(json!({"constraints":clauses.len(),"offsets":offsets}));
                eprintln!(
                    "refinement round {} selected {} bytes",
                    rounds.len(),
                    offsets.len()
                );
            }

            evidence.push(json!({"room":room,"pairs":conflicts.len(),"rounds":rounds}));
            rooms.insert(room, offsets);
        }
        let report = json!({
            "training":self.states.len(), "rooms":rooms,"pairs":total,
            "unresolved":missing.len(), "unexplained":missing, "evidence":evidence
        });
        Ok((rooms, report))
    }

    fn test(
        &mut self,
        target: &Target,
        fresh: impl Fn() -> Vm + Send + Sync,
        action: &str,
        rooms: &Projection,
    ) -> Result<Value> {
        let trials = (0..self.commands.len())
            .into_par_iter()
            .map_init(fresh, |vm, i| -> Result<_> {
                let Outcome::Next(s) = play(vm, &self.states[i], action, &target.goal, false)?
                else {
                    return Ok(None);
                };
                let w = World::read(&s.memory)?;
                let offsets = rooms.get(&w.room).map_or(&[][..], Vec::as_slice);
                let mut counts = [0usize; 4];
                let mut repeat = false;
                let mut failures = Vec::new();
                let mut example = None;
                for (id, group) in self.classes.iter().enumerate() {
                    let original = World::read(&self.states[group[0]].memory)?;
                    if original.room != w.room || original.objects != w.objects {
                        continue;
                    }
                    let mut matches = group
                        .iter()
                        .copied()
                        .filter(|&k| same(&s, &self.states[k], offsets));
                    let Some(k) = matches.next() else { break };
                    if matches.any(|j| self.labels[k] != self.labels[j]) {
                        break;
                    }
                    repeat = group.iter().any(|&j| s == self.states[j]);
                    let mut label = Vec::new();
                    for &j in group.iter().take_while(|&&j| j < self.commands.len()) {
                        let hit = target.reaches(vm, &s, self.commands[j..].iter().copied())?;
                        if hit {
                            label.push(j + 1);
                        }
                        let predicted = self.accepts(k, j);
                        if predicted != hit {
                            failures.push((i + 1, j + 1, predicted));
                        }
                        counts[2 * usize::from(predicted) + usize::from(hit)] += 1;
                    }
                    if !failures.is_empty() {
                        example = Some((id, s, label));
                    }
                    break;
                }
                Ok(Some((counts, repeat, failures, example)))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut sums = [0; 4];
        let mut matched = 0;
        let mut exact = 0;
        let mut counterexamples = Vec::new();
        for (row, repeat, failures, example) in trials.iter().flatten() {
            if let Some((id, s, label)) = example {
                ensure!(!repeat, "identical prompt gave conflicting outcomes");
                self.classes[*id].push(self.states.len());
                self.states.push(s.clone());
                self.labels.push(label.clone());
            }
            counterexamples.extend_from_slice(failures);
            exact += usize::from(*repeat);
            matched += usize::from(*row != [0; 4]);
            for (sum, x) in sums.iter_mut().zip(row) {
                *sum += x;
            }
        }
        Ok(json!({
            "action":action, "forks":trials.len(),
            "terminal":trials.iter().filter(|r|r.is_none()).count(),
            "matched":matched, "repeated_prompts":exact,
            "predictions":sums.iter().sum::<usize>(), "wrong":sums[1]+sums[2],
            "tn":sums[0], "fn":sums[1], "fp":sums[2], "tp":sums[3],
            "counterexamples":counterexamples
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicting_probe_teaches_the_missing_counter() -> Result<()> {
        let story = std::fs::read("target/counter.z3")?;
        let fresh = || crate::machine(&story, 1);
        let mut vm = fresh();
        let target = Target {
            goal: crate::Goal::parse("Expired")?,
            relations: None,
        };
        let Outcome::Next(mut state) = crate::advance(&mut vm, &target.goal, false)? else {
            panic!()
        };
        for _ in 0..6 {
            let Outcome::Next(next) = play(&mut vm, &state, "tick", &target.goal, false)? else {
                panic!()
            };
            state = next;
        }
        let mut data = Data {
            states: vec![state],
            commands: &["tick"],
            classes: vec![vec![0]],
            labels: vec![vec![]],
        };
        let (empty, _) = data.learn(&target, fresh)?;
        assert!(empty.is_empty());
        let failure = data.test(&target, fresh, "tock", &empty)?;
        assert_eq!(failure["counterexamples"], json!([[1, 1, false]]));
        let (key, _) = data.learn(&target, fresh)?;
        assert_eq!(key.values().next().unwrap(), &[vm.globals_base() + 7]);
        let checked = data.test(&target, fresh, "another", &key)?;
        assert_eq!(checked["tp"], 1);
        assert_eq!(checked["wrong"], 0);
        Ok(())
    }
}

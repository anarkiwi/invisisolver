//! Guarded prompt-to-prompt transitions learned from VM memory accesses.
use super::{Outcome, Run, State};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Counter {
    addr: usize,
    step: i16,
    bound: Option<i16>,
}

impl Counter {
    pub(super) fn extract(
        globals: usize,
        accesses: &[u8],
        updates: &[(usize, u16, i16, Option<i16>)],
    ) -> Vec<Self> {
        updates
            .iter()
            .filter_map(|&(_, global, step, bound)| {
                let addr = globals + 2 * usize::from(global);
                // INC/DEC themselves account for one word read and one word write.
                (accesses.get(addr..addr + 2) == Some(&[2, 2][..])).then_some(Self {
                    addr,
                    step,
                    bound,
                })
            })
            .collect()
    }

    pub fn fact(&self, state: &State) -> serde_json::Value {
        serde_json::json!({"address":self.addr,"delta":self.step,"bound":self.bound,"test":self.bound.map(|_|self.branch(state))})
    }

    fn next(&self, state: &State) -> i16 {
        let i = self.addr;
        i16::from_be_bytes([state.memory[i], state.memory[i + 1]]).wrapping_add(self.step)
    }

    fn branch(&self, state: &State) -> bool {
        self.bound.is_some_and(|limit| {
            if self.step > 0 {
                self.next(state) > limit
            } else {
                self.next(state) < limit
            }
        })
    }
}

pub(super) struct Job {
    pub first: usize,
    position: usize,
    pub command: String,
    rest: Vec<(usize, usize)>,
}

impl Job {
    pub fn single((position, (first, command)): (usize, (usize, String))) -> Self {
        Self {
            first,
            position,
            command,
            rest: Vec::new(),
        }
    }

    pub fn group(
        requests: impl Iterator<Item = (usize, String)>,
        states: &[State],
    ) -> anyhow::Result<VecDeque<Self>> {
        let mut controls = HashMap::new();
        let ids = states
            .iter()
            .map(|state| {
                let mut key = (**state).clone();
                key.memory = Vec::new();
                let n = controls.len();
                *controls.entry(key).or_insert(n)
            })
            .collect::<Vec<_>>();
        let mut groups = HashMap::new();
        let mut jobs = VecDeque::<Job>::new();
        for (count, (i, cmd)) in requests.enumerate() {
            anyhow::ensure!(count < 1_000_000, "symbolic frontier budget exceeded");
            let index = *groups.entry((ids[i], cmd.clone())).or_insert_with(|| {
                jobs.push_back(Self::single((count, (i, cmd))));
                jobs.len() - 1
            });
            if jobs[index].position != count {
                jobs[index].rest.push((count, i));
            }
        }
        Ok(jobs)
    }

    pub fn split(&mut self, states: &[State], paths: &[Run], pending: &mut VecDeque<Self>) {
        let mut buckets = BTreeMap::new();
        self.rest.retain(|&(position, i)| {
            let Some(key) = mismatch(&states[self.first], &states[i], paths) else {
                return true;
            };
            let job = buckets
                .entry(key)
                .or_insert_with(|| Self::single((position, (i, self.command.clone()))));
            if job.position != position {
                job.rest.push((position, i));
            }
            false
        });
        pending.extend(buckets.into_values());
    }

    pub fn members(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        std::iter::once((self.position, self.first)).chain(self.rest.iter().copied())
    }
}

// All members share control state. A failed guard partitions the remaining requests.
fn mismatch(from: &State, state: &State, paths: &[Run]) -> Option<(usize, u8)> {
    for path in paths {
        for &i in &path.reads {
            if from.memory[i] != state.memory[i]
                && !path.counters.iter().any(|c| i == c.addr || i == c.addr + 1)
            {
                return Some((i, state.memory[i]));
            }
        }
        for c in &path.counters {
            if c.branch(from) != c.branch(state) {
                return Some((c.addr, u8::from(c.branch(state))));
            }
        }
    }
    None
}

pub fn apply(paths: &[Run], state: &State) -> Vec<Run> {
    let mut paths = paths.to_vec();
    for path in &mut paths {
        for counter in &path.counters {
            let bytes = counter.next(state).to_be_bytes();
            for (i, value) in &mut path.writes {
                if let Some(&b) = bytes.get(i.wrapping_sub(counter.addr)) {
                    *value = b;
                }
            }
        }
        if let Outcome::Next(next) = &mut path.result {
            let memory = &mut Arc::make_mut(next).memory;
            memory.copy_from_slice(&state.memory);
            for &(i, v) in &path.writes {
                memory[i] = v;
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Goal, advance, graph::observe, machine};

    #[test]
    fn wrapping_counter_with_signed_guard() -> anyhow::Result<()> {
        let mut vm = machine(&std::fs::read("target/counter.z3")?, 1);
        let goal = Goal::Text("Expired".into());
        let Outcome::Next(root) = advance(&mut vm, &goal, false)? else {
            panic!()
        };
        let addr = vm.globals_base() + 6;
        let paths = observe(&mut vm, &root, "wait", &goal, false, true)?;
        assert_eq!(
            paths[0].counters,
            [Counter {
                addr,
                step: 1,
                bound: Some(7)
            }]
        );
        for ticks in [6i16, 7, 8, i16::MAX, i16::MIN] {
            let mut other = root.clone();
            Arc::make_mut(&mut other).memory[addr..addr + 2].copy_from_slice(&ticks.to_be_bytes());
            let actual = observe(&mut vm, &other, "wait", &goal, false, true)?;
            if matches!(ticks, 7 | 8) {
                assert!(matches!(actual[0].result, Outcome::Hit));
                assert!(mismatch(&root, &other, &paths).is_some());
            } else {
                assert_eq!(mismatch(&root, &other, &paths), None);
                assert_eq!(apply(&paths, &other), actual);
            }
        }
        Ok(())
    }
}

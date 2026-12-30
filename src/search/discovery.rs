//! Retry blocked actions when another command changes their observed inputs.
use super::{Level, Node, Outcome};
use crate::{
    goal,
    vm::{Game, State, Turn},
};
use dezorkify::{Machine, Observer, Pcs};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default)]
pub(crate) struct Trace<const EFFECTS: bool = true> {
    started: bool,
    written: Pcs,
    effects: BTreeSet<u32>,
    pub(crate) reads: Pcs,
    pub(crate) reset: bool,
}

impl<const EFFECTS: bool> Observer for Trace<EFFECTS> {
    const MEMORY: bool = true;
    const STEPS: bool = EFFECTS;

    fn step(&mut self, _: &Machine, _: u32) -> bool {
        self.started = true;
        true
    }

    fn read(&mut self, _: u32, address: u32, size: u8, _: u16) {
        for byte in address..address + u32::from(size) {
            if !self.written.contains(byte) {
                self.reads.insert(byte);
            }
        }
    }

    fn write(&mut self, _: u32, address: u32, size: u8, _: u16, _: u16) {
        let bytes = address..address + u32::from(size);
        for byte in bytes.clone() {
            self.written.insert(byte);
        }
        // Resuming a line writes the text and token buffers before the first step.
        if EFFECTS && self.started {
            self.effects.extend(bytes);
        }
    }

    fn reset(&mut self, _: u32) {
        self.reset = true;
    }
}

impl Trace<false> {
    pub(crate) fn unchanged(&self, before: &[u8], after: &[u8], outputs: bool) -> bool {
        let same = |bytes: &Pcs| {
            bytes
                .iter()
                .map(|at| at as usize)
                .take_while(|&at| at < before.len())
                .all(|at| before[at] == after[at])
        };
        same(&self.reads) && (!outputs || same(&self.written))
    }
}

/// Bytes overwritten before any read in every observed probe.
#[derive(Default)]
pub(super) struct Scratch(Option<BTreeSet<u32>>);

impl Scratch {
    pub(super) fn refine(&mut self, trace: &Trace) {
        let common = self.0.get_or_insert_with(|| trace.written.iter().collect());
        common.retain(|&at| trace.written.contains(at) && !trace.reads.contains(at));
    }

    pub(super) fn exclude(&self, trace: &mut Trace) {
        if let Some(common) = &self.0 {
            trace.effects.retain(|at| !common.contains(at));
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Block {
    Death,
    Idle,
    End,
}

#[derive(Clone)]
struct Guard {
    reason: Block,
    reads: Arc<Pcs>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Resolution {
    producer: usize,
    consumer: usize,
    blocked: Block,
    changes: Vec<(u32, u8, u8)>,
}

#[derive(Default)]
pub(super) struct Guards {
    sleeping: BTreeMap<usize, Guard>,
    awakened: BTreeMap<usize, Resolution>,
}

impl Guards {
    pub(super) fn allows(&self, command: usize) -> bool {
        !self.sleeping.contains_key(&command)
    }

    pub(super) fn resolution(&self, command: usize) -> Option<Resolution> {
        self.awakened.get(&command).cloned()
    }

    pub(super) fn count(&self, level: &mut Level) {
        level.candidate_links += self.awakened.len();
        level.skipped += self.sleeping.len();
        level.skipped_deaths += self
            .sleeping
            .values()
            .filter(|g| matches!(g.reason, Block::Death))
            .count();
    }

    pub(super) fn observe(
        &mut self,
        command: usize,
        trace: Trace,
        turn: &Turn,
        outcome: &Outcome,
        before: &State,
        level: &mut Level,
    ) -> bool {
        let volatile = trace.reset || turn.random;
        let reason = if goal::death_banner(&turn.text) {
            level.deaths += 1;
            Block::Death
        } else {
            match outcome {
                Outcome::End => {
                    level.ended += 1;
                    Block::End
                }
                Outcome::Next(after)
                    if !volatile
                        && before.snapshot().pc() == after.snapshot().pc()
                        && before
                            .snapshot()
                            .changes(after.snapshot())
                            .into_iter()
                            .all(|range| trace.effects.range(range).next().is_none()) =>
                {
                    level.idle += 1;
                    Block::Idle
                }
                _ => return false,
            }
        };
        if !volatile {
            self.sleeping.insert(
                command,
                Guard {
                    reason,
                    reads: Arc::new(trace.reads),
                },
            );
        }
        true
    }

    fn inherit(
        &mut self,
        game: &Game,
        parent: &Node,
        child: &State,
        producer: usize,
        failures: &Self,
    ) {
        let (before, after) = (parent.state.snapshot(), child.snapshot());
        if before.pc() != after.pc() {
            return;
        }
        let delta = before.changes(after);
        for (&command, guard) in parent
            .guards
            .iter()
            .flat_map(|g| &g.sleeping)
            .chain(&failures.sleeping)
        {
            let changes: Vec<_> = delta
                .iter()
                .cloned()
                .flatten()
                .filter(|&at| guard.reads.contains(at))
                .map(|at| {
                    (
                        at,
                        before.byte(&game.program, at).unwrap(),
                        after.byte(&game.program, at).unwrap(),
                    )
                })
                .collect();
            if changes.is_empty() {
                self.sleeping.insert(command, guard.clone());
            } else {
                self.awakened.insert(
                    command,
                    Resolution {
                        producer,
                        consumer: command,
                        blocked: guard.reason,
                        changes,
                    },
                );
            }
        }
    }
}

pub(super) fn propagate(game: &Game, nodes: &mut [Node], next: &mut [Node], failures: &[Guards]) {
    let base = nodes.len() - failures.len();
    for child in next {
        let (node, command) = child.parent.unwrap();
        let parent = &nodes[node];
        child.resolution = parent
            .guards
            .as_ref()
            .and_then(|g| g.resolution(command))
            .map(Box::new);
        if let Some(guards) = &mut child.guards {
            guards.inherit(game, parent, &child.state, command, &failures[node - base]);
        }
    }
    for node in &mut nodes[base..] {
        node.guards = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_before_overwrite_is_a_dependency_even_for_a_partial_word() {
        let mut trace = Trace::default();
        trace.write(0, 41, 1, 0, 0);
        trace.read(0, 40, 2, 0);
        trace.write(0, 40, 2, 0, 1);
        assert_eq!(trace.reads.iter().collect::<Vec<_>>(), [40]);
        let mut scratch = Scratch::default();
        scratch.refine(&trace);
        assert_eq!(scratch.0, Some(BTreeSet::from([41])));
        let mut other = Trace::default();
        other.read(0, 41, 1, 0);
        scratch.refine(&other);
        assert!(scratch.0.unwrap().is_empty());
    }
}

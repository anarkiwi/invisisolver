//! Schedule representatives first and keep exact transitions for recovery.
use super::{Level, Node, Outcome};
use crate::{
    goal, objects,
    vm::{Game, State, Turn},
};
use dezorkify::{Mask, Observer, Pcs, Seen, Snapshot};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct Effects {
    live: Pcs,
    last_read: Option<(u32, u32, u8, u16)>,
    expired: Option<u32>,
    positive: Pcs,
    callback: Option<(u32, u32, u32, u16)>,
    tests: Vec<Test>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Test {
    timer: u32,
    slot: u32,
    routine: u32,
    packed: u16,
    pc: u32,
    address: u32,
    value: u16,
    taken: bool,
}

impl Observer for Effects {
    const MEMORY: bool = true;
    const FLOW: bool = true;

    fn read(&mut self, pc: u32, at: u32, size: u8, value: u16) {
        self.last_read = Some((pc, at, size, value));
        if size == 2 && value as i16 > 0 {
            self.positive.insert(at);
        }
    }

    fn write(&mut self, _: u32, at: u32, size: u8, old: u16, new: u16) {
        if size == 2 && self.positive.contains(at) && new < old {
            self.live.insert(at);
            self.live.insert(at + 1);
            if new == 0 {
                self.expired = Some(at);
                self.last_read = None;
            }
        }
    }

    fn call(&mut self, _: u32, routine: u32, _: &[u16]) {
        self.callback = None;
        if let Some(timer) = self.expired.take()
            && let Some((_, slot, 2, packed)) = self.last_read
            && slot != timer
            && packed != 0
        {
            self.callback = Some((timer, slot, routine, packed));
        }
    }

    fn leave(&mut self, _: u32, _: u32, _: Option<u16>) {
        self.callback = None;
        self.expired = None;
    }

    fn branch(&mut self, pc: u32, taken: bool) {
        if let Some((source, address, size, value)) = self.last_read
            && source == pc
        {
            for at in address..address + u32::from(size) {
                self.live.insert(at);
            }
            if size == 2
                && let Some((timer, slot, routine, packed)) = self.callback
            {
                self.tests.push(Test {
                    timer,
                    slot,
                    routine,
                    packed,
                    pc,
                    address,
                    value,
                    taken,
                });
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Guide {
    // A missing entry is untested. None records a tested dead end.
    cache: HashMap<(Snapshot, usize), Option<State>>,
    pub fallback: bool,
    live: Pcs,
    hazards: BTreeSet<Test>,
}

#[derive(Serialize)]
pub(crate) struct Protection {
    callback: u32,
    timer: u32,
    guard: u32,
    remaining: u16,
    command: usize,
}

impl Guide {
    pub fn lookup(&self, state: &State, command: usize) -> Option<Outcome> {
        self.cache
            .get(&(state.snapshot().clone(), command))
            .map(|s| s.clone().map_or(Outcome::End, Outcome::Next))
    }

    pub fn remember(
        &mut self,
        before: &State,
        command: usize,
        outcome: &Outcome,
        turn: &Turn,
        limit: usize,
    ) {
        if self.cache.len() >= limit {
            return;
        }
        let state = match outcome {
            Outcome::Next(state) if !goal::death_banner(&turn.text) => Some(state.clone()),
            _ => None,
        };
        self.cache
            .insert((before.snapshot().clone(), command), state);
    }

    pub fn observe(
        &mut self,
        game: &Game,
        state: &State,
        inputs: &Pcs,
        effects: Effects,
        lost: bool,
        stats: &mut Level,
    ) {
        for at in effects.live.iter().filter(|&at| inputs.contains(at)) {
            self.live.insert(at);
        }
        for test in effects.tests {
            let read = |at| state.snapshot().word(&game.program, at);
            if read(test.slot) != Some(test.packed)
                || game.program.story().layout().routine(test.packed) != test.routine
                || read(test.timer).is_none_or(|n| n as i16 <= 0)
                || !inputs.contains(test.timer)
                || !inputs.contains(test.timer + 1)
            {
                continue;
            }
            if lost && read(test.address) == Some(test.value) {
                if self.hazards.insert(test) {
                    stats.hazards += 1;
                }
            } else if !lost
                && self.hazards.iter().any(|prior| {
                    prior.taken != test.taken
                        && prior.pc == test.pc
                        && prior.routine == test.routine
                        && prior.timer == test.timer
                        && prior.slot == test.slot
                        && prior.address == test.address
                })
            {
                stats.survived += 1;
            }
        }
    }

    fn projection(&self, game: &Game) -> Mask {
        let layout = game.program.story().layout();
        let mut keep = self.live.clone();
        for at in objects::entries(game.story()) {
            keep.insert(at as u32);
        }
        for at in [layout.globals].into_iter().chain(
            self.hazards
                .iter()
                .flat_map(|h| [h.timer, h.slot, h.address]),
        ) {
            keep.insert(at);
            keep.insert(at + 1);
        }
        let mut start = 0;
        let mut ignored = Vec::new();
        for at in keep.iter().take_while(|&a| a < layout.static_base) {
            if start < at {
                ignored.push(start..at);
            }
            start = at + 1;
        }
        ignored.push(start..layout.static_base);
        Mask::new(&ignored, false)
    }

    /// Group only peers at one depth. Later probes may reveal more live bytes.
    pub fn prioritize(&self, game: &Game, nodes: &[Node], next: &mut Vec<Node>, stats: &mut Level) {
        if next.is_empty() {
            return;
        }
        let mut seen = Seen::new(self.projection(game));
        let representatives = seen.add(
            &next
                .iter()
                .map(|n| n.state.snapshot().clone())
                .collect::<Vec<_>>(),
        );
        let mut unique = representatives.into_iter();
        next.retain(|_| unique.next().unwrap());
        stats.grouped = stats.fresh - next.len();

        if self.hazards.is_empty() {
            return;
        }
        let layout = game.program.story().layout();
        let word = |node: &Node, at| node.state.snapshot().word(&game.program, at);
        let pending = |node: &Node, h: &Test| {
            let delay = word(node, h.timer)?;
            let callback = layout.routine(word(node, h.slot)?);
            (callback == h.routine && delay as i16 > 0).then_some(delay)
        };
        // Compare only siblings. A shorter outstanding countdown has priority.
        let mut preferred = HashMap::new();
        for (i, child) in next.iter().enumerate() {
            let (parent, command) = child.parent.unwrap();
            let before = &nodes[parent];
            for h in &self.hazards {
                if let Some(due) = pending(before, h)
                    && let Some(remaining) = pending(child, h)
                    && word(before, h.address) == Some(h.value)
                    && word(child, h.address) != Some(h.value)
                {
                    let (first, choices) = preferred
                        .entry(parent)
                        .or_insert_with(|| (due, BTreeSet::new()));
                    if due < *first {
                        *first = due;
                        choices.clear();
                    }
                    if due == *first {
                        choices.insert(i);
                    }
                    stats.protections.push(Protection {
                        callback: h.routine,
                        timer: h.timer,
                        guard: h.address,
                        remaining,
                        command,
                    });
                }
            }
        }
        let count = next.len();
        let mut index = 0;
        next.retain(|n| {
            let keep = preferred
                .get(&n.parent.unwrap().0)
                .is_none_or(|(_, ids)| ids.contains(&index));
            index += 1;
            keep
        });
        stats.postponed = count - next.len();
    }
}

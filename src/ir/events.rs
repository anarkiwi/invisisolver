//! Counter comparisons and object predicates dominating callback effects.
use super::{Atom::*, Function, Op, Vm};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Event {
    pub routine: usize,
    pub effect: usize,
    pub update: usize,
    pub random: bool,
    pub slot: u8,
    pub delta: i8,
    pub trigger: u16,
    pub actor: u8,
    pub container: u8,
    pub inside: bool,
    pub moved: Option<u8>,
}

impl Event {
    fn ticks(self, value: u16) -> usize {
        usize::from(if self.delta > 0 {
            self.trigger.wrapping_sub(value)
        } else {
            value.wrapping_sub(self.trigger)
        })
    }
}

pub(super) fn rules(base: usize, f: &Function) -> Vec<Event> {
    if !f.defs.values().any(|d| d.op == Op::Inside) {
        return Vec::new();
    }
    let sources = super::memory::reaching_globals(f);
    let mut events = Vec::new();
    for e in &f.effects {
        if !matches!(
            e.op,
            Op::Move | Op::Random | Op::ClearAttribute | Op::SetAttribute
        ) {
            continue;
        }
        let tests = || {
            f.guards
                .get(&e.pc)
                .into_iter()
                .flatten()
                .filter_map(|&(pc, truth)| {
                    let Ref(id) = f.tests.get(&pc)?.value else {
                        return None;
                    };
                    Some((&f.defs[&id], truth))
                })
        };
        for (test, truth) in tests() {
            let (true, Op::EqAny, [Global { slot, at }, Word(trigger)]) =
                (truth, &test.op, test.args.as_slice())
            else {
                continue;
            };
            let Some(write) = sources.get(&(*at, *slot)) else {
                continue;
            };
            let [Ref(id)] = write.args.as_slice() else {
                continue;
            };
            let step = &f.defs[id];
            if !matches!(step.args.as_slice(),[Global{slot:src,..},Word(1)] if src==slot) {
                continue;
            }
            let delta = match step.op {
                Op::Add => 1,
                Op::Sub => -1,
                _ => continue,
            };
            for (guard, inside) in tests() {
                let (Op::Inside, [Word(actor @ 1..=255), Word(container @ 1..=255)]) =
                    (&guard.op, guard.args.as_slice())
                else {
                    continue;
                };
                events.push(Event {
                    routine: base,
                    effect: e.pc,
                    update: write.pc,
                    random: e.op == Op::Random,
                    slot: *slot,
                    trigger: *trigger,
                    delta,
                    actor: *actor as u8,
                    container: *container as u8,
                    inside,
                    moved: match (&e.op, e.args.first()) {
                        (Op::Move, Some(Word(id @ 1..=255))) => Some(*id as u8),
                        _ => None,
                    },
                });
            }
        }
    }
    events
}

#[derive(Default)]
pub(crate) struct Tracker {
    indirect: BTreeMap<usize, bool>,
    callbacks: BTreeMap<usize, Vec<Event>>,
}

impl Tracker {
    pub fn forecast(
        &mut self,
        vm: &Vm,
        choices: &encrusted_heart::zmachine::Choices,
        before: &[u8],
        after: &[u8],
        remaining: usize,
    ) -> Vec<Event> {
        use encrusted_heart::instruction::Operand;
        let mut events = Vec::new();
        for &(pc, base) in &choices.calls {
            if base == 0
                || !*self.indirect.entry(pc).or_insert_with(|| {
                    matches!(
                        vm.decode_instruction(pc).operands.first(),
                        Some(Operand::Variable(_))
                    )
                })
            {
                continue;
            }
            for &rule in self
                .callbacks
                .entry(base)
                .or_insert_with(|| {
                    Function::lift(vm, vm.debug_memory(), base)
                        .map(|f| rules(base, &f))
                        .unwrap_or_default()
                })
                .iter()
            {
                let at = vm.globals_base() + 2 * usize::from(rule.slot);
                let read = |mem: &[u8]| u16::from_be_bytes([mem[at], mem[at + 1]]);
                let current = read(after);
                if choices.updates.iter().any(|&(at, slot, delta, _)| {
                    at == rule.update
                        && slot == u16::from(rule.slot)
                        && delta == i16::from(rule.delta)
                }) && read(before).wrapping_add_signed(i16::from(rule.delta)) == current
                    && (1..=remaining).contains(&rule.ticks(current))
                    && !events.contains(&rule)
                {
                    events.push(rule);
                }
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use encrusted_heart::zmachine::Choices;

    #[test]
    fn countdown_and_barrier() -> Result<()> {
        let mut story = std::fs::read("target/timed.z3")?;
        let base = story.len();
        let guarded = [0x41, 16, 0, 0x40, 0x06, 3, 5, 0x40, 0x0e, 4, 5, 0xb0];
        story.extend([0, 0x96, 16]);
        story.extend(guarded);
        let other = story.len();
        story.extend([0, 0x96, 16, 0xe1, 0x57, 100, 0, 2]);
        story.extend(guarded);
        let dispatch = story.len();
        story.extend([0xe0, 0xbf, 17, 18]);
        let vm = crate::machine(&story, 1);
        let events = rules(base, &Function::lift(&vm, &story, base)?);
        assert_eq!(events.len(), 1);
        assert_eq!(
            (events[0].actor, events[0].container, events[0].moved),
            (3, 5, Some(4))
        );
        assert!(rules(other, &Function::lift(&vm, &story, other)?).is_empty());
        let mut tracker = Tracker::default();
        let mut choices = Choices {
            calls: vec![(dispatch, base)],
            ..Choices::default()
        };
        let mut before = story.clone();
        let at = vm.globals_base();
        before[at..at + 2].copy_from_slice(&3u16.to_be_bytes());
        let mut after = before.clone();
        after[at + 1] = 2;
        assert!(
            tracker
                .forecast(&vm, &choices, &before, &after, 2)
                .is_empty()
        );
        choices.updates.push((base + 1, 0, -1, None));
        assert!(
            tracker
                .forecast(&vm, &choices, &before, &after, 1)
                .is_empty()
        );
        assert_eq!(tracker.forecast(&vm, &choices, &before, &after, 2), events);
        assert!(
            tracker
                .forecast(&vm, &choices, &after, &after, 2)
                .is_empty()
        );
        Ok(())
    }
}

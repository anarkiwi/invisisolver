//! Width-one novelty over commands and object tests observed during dispatch.
use crate::{goal, objects, plan::Step};
use std::collections::{BTreeMap, HashMap};

#[derive(Default, serde::Serialize)]
pub(super) struct Exploration {
    local_offers: usize,
    local_repeats: usize,
    first: usize,
    changed: usize,
    deferred: usize,
    pub(super) retried: usize,
    #[serde(skip)]
    sites: HashMap<(usize, u16), Tests>,
}

// None means both values of the attribute have already been offered.
type Tests = BTreeMap<(u16, u8), Option<bool>>;

fn site(mem: &[u8], id: usize, step: Option<&Step>) -> (usize, u16) {
    (
        id,
        step.map_or_else(|| goal::global(mem, 0) as u16, Step::origin_room),
    )
}

impl Exploration {
    pub(super) fn local(&mut self, mem: &[u8], id: usize, step: &Step) -> bool {
        if self.reserve(mem, id, Some(step)) {
            self.local_offers += 1;
            true
        } else {
            self.local_repeats += 1;
            false
        }
    }

    pub(super) fn offer(&mut self, mem: &[u8], id: usize, step: Option<&Step>) -> bool {
        let novel = self.reserve(mem, id, step);
        self.deferred += usize::from(!novel);
        novel
    }

    fn reserve(&mut self, mem: &[u8], id: usize, step: Option<&Step>) -> bool {
        use std::collections::hash_map::Entry;
        match self.sites.entry(site(mem, id, step)) {
            Entry::Vacant(entry) => {
                entry.insert(Tests::new());
                self.first += 1;
                true
            }
            Entry::Occupied(mut entry) => {
                let mut new = false;
                for (&(object, bit), seen) in entry.get_mut() {
                    if seen.is_some_and(|old| old != objects::flag(mem, object, bit)) {
                        *seen = None;
                        new = true;
                    }
                }
                if new {
                    self.changed += 1;
                }
                new
            }
        }
    }

    pub(super) fn learn(
        &mut self,
        before: &[u8],
        id: usize,
        step: Option<&Step>,
        tests: impl IntoIterator<Item = (u16, u8, bool)>,
    ) {
        let site = self.sites.entry(site(before, id, step)).or_default();
        for (object, bit, _) in tests {
            site.entry((object, bit))
                .or_insert_with(|| Some(objects::flag(before, object, bit)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_a_tested_bit_reopens_the_command_once() {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[17] = 5;
        let mut queue = Exploration::default();
        assert!(queue.offer(&mem, 1, None));
        assert!(!queue.offer(&mem, 1, None));
        queue.learn(&mem, 1, None, [(2, 1, true)]);
        let byte = objects::flag_byte(&mem, 2, 1);
        mem[byte] = 128;
        assert!(!queue.offer(&mem, 1, None));
        mem[byte] |= 64;
        assert!(queue.offer(&mem, 1, None));
        assert!(!queue.offer(&mem, 1, None));
        mem[byte] = 0;
        assert!(!queue.offer(&mem, 1, None));
        mem[17] = 6;
        assert!(queue.offer(&mem, 1, None));
        assert_eq!((queue.first, queue.changed, queue.deferred), (2, 1, 4));
    }
}

//! Attribute each net object change to the last instruction changing its bytes.
use super::{Leaf, objects, rows};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Write {
    pub(crate) pc: u32,
    pub(crate) at: usize,
    pub(crate) changed: u16,
    pub(crate) size: u8,
}

pub(super) fn last(mem: &[u8], writes: &[Write], effect: &Leaf) -> Option<u32> {
    let (at, mask) = match *effect {
        Leaf::Parent(id, _) => (objects::parent_address(mem, id), 255),
        Leaf::Flag(id, bit, _) => (objects::flag_byte(mem, id, bit), 128 >> (bit % 8)),
        _ => return None,
    };
    writes.iter().rev().find_map(|w| {
        let i = at.checked_sub(w.at)?;
        let byte = usize::from(w.size).checked_sub(i + 1)?;
        (w.changed & (mask << (8 * byte)) != 0).then_some(w.pc)
    })
}

#[derive(Default, Serialize)]
struct Counts {
    concrete: usize,
    dynamic: usize,
    missing: usize,
}

struct Writer {
    object: Option<u64>,
    flag: Option<(Option<u64>, Option<u64>)>,
}

impl Writer {
    fn consistent(&self, effect: &Leaf) -> Option<bool> {
        let (id, known) = match (&self.flag, effect) {
            (None, Leaf::Parent(id, _)) => (*id, true),
            (Some((bit, v)), Leaf::Flag(id, b, set))
                if bit.is_none_or(|n| n == u64::from(*b))
                    && v.is_none_or(|n| n == u64::from(*set)) =>
            {
                (*id, bit.is_some())
            }
            _ => return None,
        };
        self.object
            .is_none_or(|o| o == u64::from(id))
            .then_some(known && self.object.is_some())
    }
}

#[derive(Default, Serialize)]
pub(super) struct Coverage {
    #[serde(skip)]
    writers: HashMap<u32, Writer>,
    #[serde(skip)]
    setters: HashMap<u32, u8>,
    counter_writes: usize,
    counters: BTreeSet<u8>,
    turns: usize,
    changed_turns: usize,
    parents: Counts,
    attributes: Counts,
    observed_writers: BTreeSet<u32>,
}

impl Coverage {
    pub(super) fn new(ir: &Value) -> Self {
        let mut index = Self::default();
        for region in rows(&ir["dependencies"]["regions"]) {
            let object = region["object"].as_u64();
            for site in rows(&region["writers"]) {
                let flag = match region["kind"].as_str() {
                    Some("link") if region["link"] == "parent" => None,
                    Some("attribute") => Some((region["bit"].as_u64(), site["literal"].as_u64())),
                    _ => continue,
                };
                if let Some(pc) = site["pc"].as_u64().and_then(|pc| pc.try_into().ok()) {
                    index.writers.insert(pc, Writer { object, flag });
                }
            }
        }
        for counter in rows(&ir["totals"]["counters"]) {
            if let Some(v @ 16..=255) = counter["variable"].as_u64() {
                for pc in rows(&counter["setters"])
                    .iter()
                    .filter_map(|s| s["pc"].as_u64())
                {
                    index.setters.insert(pc as u32, (v - 16) as u8);
                }
            }
        }
        index
    }

    pub(super) fn observe(&mut self, before: &[u8], after: &[u8], objects: u16, writes: &[Write]) {
        self.turns += 1;
        let mut changed = false;
        let mut record = |effect: Leaf| {
            changed = true;
            let counts = match effect {
                Leaf::Parent(..) => &mut self.parents,
                _ => &mut self.attributes,
            };
            let writer = last(after, writes, &effect).and_then(|pc| {
                let fixed = self.writers.get(&pc)?.consistent(&effect)?;
                self.observed_writers.insert(pc);
                Some(fixed)
            });
            match writer {
                Some(true) => counts.concrete += 1,
                Some(false) => counts.dynamic += 1,
                None => counts.missing += 1,
            }
        };
        for id in 1..=objects {
            let parent = objects::parent(after, id);
            if parent != objects::parent(before, id) {
                record(Leaf::Parent(id, parent));
            }
            for (bit, value) in objects::flipped(before, after, id) {
                record(Leaf::Flag(id, bit, value));
            }
        }
        self.changed_turns += usize::from(changed);
        for w in writes {
            if let Some(&slot) = self.setters.get(&w.pc)
                && w.size == 2
                && w.at == objects::globals(after) + 2 * usize::from(slot)
            {
                self.counter_writes += 1;
                self.counters.insert(slot);
            }
        }
    }
    pub(super) fn report(&self) -> Value {
        json!(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attributes_net_changes_by_byte_bit_and_last_writer() {
        let mut coverage = Coverage::new(&json!({"dependencies":{"regions":[
            {"kind":"link","link":"parent","object":1,"writers":[{"pc":10}]},
            {"kind":"attribute","object":1,"bit":0,"writers":[{"pc":20,"literal":1}]},
            {"kind":"attribute","object":null,"bit":1,"writers":[{"pc":21,"literal":1}]}
        ]},"totals":{"counters":[{"variable":17,"setters":[{"pc":30}]}]}}));
        let mut old = [0; 128];
        old[0] = 3;
        old[11] = 32;
        let mut new = old;
        let a = objects::flag_byte(&new, 1, 0);
        new[a] = 0xe0;
        new[a + 4] = 2;
        let write = |pc, at, changed| Write {
            pc,
            at,
            changed,
            size: 1,
        };
        let mut trace = vec![
            write(10, a + 4, 2),
            write(20, a, 128),
            write(21, a, 64),
            write(20, a + 1, 128),
            Write {
                pc: 30,
                at: 2,
                changed: 1,
                size: 2,
            },
        ];
        coverage.observe(&old, &new, 2, &trace);
        trace.push(write(90, a, 128));
        coverage.observe(&old, &new, 2, &trace);
        coverage.observe(&new, &old, 2, &[write(20, a, 128)]);
        coverage.observe(&old, &old, 2, &[]);
        assert_eq!(
            coverage.report(),
            json!({
                "turns":4,"changed_turns":3,"counter_writes":2,"counters":[1],
                "parents":{"concrete":2,"dynamic":0,"missing":1},
                "attributes":{"concrete":1,"dynamic":2,"missing":6},
                "observed_writers":[10,20,21]
            })
        );
    }
}

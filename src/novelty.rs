use anyhow::{Result, ensure};
use std::collections::HashSet;

pub struct World<'a> {
    pub room: u16,
    pub objects: &'a [u8],
    score: Option<u16>,
}

impl<'a> World<'a> {
    pub fn read(mem: &'a [u8]) -> Result<Self> {
        let word = |at: usize| -> Result<u16> {
            let bytes = mem
                .get(at..at + 2)
                .ok_or_else(|| anyhow::anyhow!("invalid V3 table"))?;
            Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
        };
        let globals = word(12)? as usize;
        let room = word(globals)?;
        let objects = word(10)? as usize + 31 * 2;
        let end = word(objects + 7)? as usize;
        ensure!(
            end > objects
                && end <= mem.len()
                && (end - objects).is_multiple_of(9)
                && end - objects <= 255 * 9,
            "unsupported object layout"
        );
        Ok(Self {
            room,
            objects: &mem[objects..end],
            score: (mem[1] & 2 == 0).then(|| word(globals + 2)).transpose()?,
        })
    }
}

pub struct Novelty {
    pairs: bool,
    seen: HashSet<(u32, u32)>,
    facts: Vec<u32>,
}

impl Novelty {
    pub fn new(pairs: bool) -> Self {
        Self {
            pairs,
            seen: HashSet::new(),
            facts: Vec::new(),
        }
    }

    pub fn admit(&mut self, root: &World, world: &World) -> bool {
        self.facts.clear();
        self.facts.push(u32::from(world.room));
        if let Some(score) = world.score {
            self.facts.push(1 << 16 | u32::from(score));
        }
        for (index, (old, new)) in root
            .objects
            .as_chunks::<9>()
            .0
            .iter()
            .zip(world.objects.as_chunks::<9>().0.iter())
            .enumerate()
        {
            if old[..5] == new[..5] {
                continue;
            }
            let object = (index as u32) << 8;
            if old[4] != new[4] {
                self.facts.push(2 << 16 | object | u32::from(new[4]));
            }
            let mut changed = u32::from_be_bytes(old[..4].try_into().unwrap())
                ^ u32::from_be_bytes(new[..4].try_into().unwrap());
            while changed != 0 {
                self.facts.push(3 << 16 | object | changed.trailing_zeros());
                changed &= changed - 1;
            }
        }
        let mut fresh = false;
        for (i, &fact) in self.facts.iter().enumerate() {
            fresh |= self.seen.insert((fact, fact));
            if self.pairs {
                for &previous in &self.facts[..i] {
                    fresh |= self.seen.insert((previous, fact));
                }
            }
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conjunction_requires_width_two() {
        let root = World {
            room: 1,
            objects: &[0; 9],
            score: Some(0),
        };
        let held = [0, 0, 0, 0, 3, 0, 0, 0, 0];
        for pairs in [false, true] {
            let mut index = Novelty::new(pairs);
            assert!(index.admit(&root, &root));
            assert!(index.admit(&root, &World { room: 2, ..root }));
            assert!(index.admit(
                &root,
                &World {
                    objects: &held,
                    ..root
                }
            ));
            let both = World {
                room: 2,
                objects: &held,
                ..root
            };
            assert_eq!(index.admit(&root, &both), pairs);
            assert!(!index.admit(&root, &both));
            assert!(index.admit(
                &root,
                &World {
                    objects: &[1, 0, 0, 1, 3, 0, 0, 0, 0],
                    ..root
                }
            ));
        }
        assert!(World::read(&[]).is_err());
    }
}

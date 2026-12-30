//! Shortest direction-only walks through safe, observed room transitions.
use crate::{
    goal,
    vm::{Turn, Vm},
};
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) struct Map {
    avoid: BTreeSet<u16>,
    location_global: Option<u8>,
    words: Vec<String>,
    all: Vec<usize>,
    exits: BTreeMap<u16, Vec<usize>>,
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn room(vm: &Vm) -> u16 {
    goal::global(vm.memory(), 0) as u16
}

impl Map {
    pub(super) fn new(
        ir: &Value,
        vm: &Vm,
        avoid: &[String],
        location_global: Option<u8>,
    ) -> Result<Self> {
        anyhow::ensure!(
            location_global.is_none_or(|n| n < 240),
            "invalid location global"
        );
        let avoid = avoid
            .iter()
            .map(|n| crate::objects::resolve(n, vm))
            .collect::<Result<_>>()?;

        let data = &ir["exits"];
        let mut words = vm.game.directions.clone();
        let mut directions = BTreeMap::new();
        for d in rows(&data["directions"]) {
            let Some(number) = d["number"].as_u64() else {
                continue;
            };
            let Some(word) = rows(&d["words"])
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
                .min_by_key(|s| (s.len(), *s))
            else {
                continue;
            };
            let index = words.iter().position(|w| w == word).unwrap_or_else(|| {
                words.push(word.to_owned());
                words.len() - 1
            });
            directions.insert(number, index);
        }
        let all: Vec<_> = (0..words.len()).collect();
        let mut exits = BTreeMap::<u16, Vec<usize>>::new();
        if data["extent"]
            .as_str()
            .is_none_or(|extent| extent == "whole")
            && rows(&data["missing"]).is_empty()
        {
            for e in rows(&data["exits"]) {
                let Some(from) = e["object"].as_u64().and_then(|n| u16::try_from(n).ok()) else {
                    continue;
                };
                let list = exits.entry(from).or_default();
                match e["direction"].as_u64().and_then(|d| directions.get(&d)) {
                    Some(&id) => list.push(id),
                    None => list.clone_from(&all),
                }
            }
            for ids in exits.values_mut() {
                ids.sort_unstable();
                ids.dedup();
            }
        }
        Ok(Self {
            words,
            all,
            exits,
            avoid,
            location_global,
        })
    }

    fn position(&self, vm: &Vm) -> (u16, i16) {
        (
            room(vm),
            self.location_global
                .map_or(0, |n| goal::global(vm.memory(), n)),
        )
    }

    pub(super) fn route(
        &self,
        vm: &mut Vm,
        to: u16,
        remaining: usize,
        probes: &mut usize,
        watch: &BTreeSet<usize>,
        safe: impl Fn(&Vm, &Turn) -> bool,
    ) -> Result<Option<Vec<String>>> {
        let start = self.position(vm);
        if start.0 == to {
            return Ok(Some(vec![]));
        }
        if remaining == 0 || *probes == 0 {
            return Ok(None);
        }
        let original = vm.state();
        let result = (|| {
            let mut parent = BTreeMap::from([(start, (start, 0usize))]);
            let mut queue = VecDeque::from([(start, 0, original.clone())]);
            while let Some((from, depth, state)) = queue.pop_front() {
                for &id in self.exits.get(&from.0).unwrap_or(&self.all) {
                    if *probes == 0 {
                        return Ok(None);
                    }
                    *probes -= 1;
                    vm.restore(&state);
                    vm.line(&self.words[id])?;
                    let turn = vm.run(watch)?;
                    let next = self.position(vm);
                    if turn.ended
                        || vm.asks_key()
                        || next.0 == 0
                        || (next.0 != to && self.avoid.contains(&next.0))
                        || parent.contains_key(&next)
                        || !safe(vm, &turn)
                    {
                        continue;
                    }
                    parent.insert(next, (from, id));
                    if next.0 == to {
                        let mut path = Vec::with_capacity(depth + 1);
                        let mut at = next;
                        while at != start {
                            let (prev, word) = parent[&at];
                            path.push(self.words[word].clone());
                            at = prev;
                        }
                        path.reverse();
                        return Ok(Some(path));
                    }
                    if depth + 1 < remaining {
                        queue.push_back((next, depth + 1, vm.state()));
                    }
                }
            }
            Ok(None)
        })();
        vm.restore(&original);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{begin, objects};
    use serde_json::json;

    #[test]
    #[ignore = "requires fixtures"]
    fn dynamic_route_obeys_limits_and_restores_the_prompt() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let mut vm = goal::boot(&story, 1)?;
        begin(&mut vm, &[])?;
        let start = room(&vm);
        let north = objects::resolve("North of House", &vm)?;
        let behind = objects::resolve("Behind House", &vm)?;
        let ir = json!({"exits":{
            "extent":"whole",
            "directions":[{"number":1,"words":["north","n"]},{"number":2,"words":["e"]}],
            "exits":[{"object":start,"direction":1,"kind":"routine"},
                     {"object":start,"direction":1,"kind":"routine"},
                     {"object":north,"direction":2,"kind":"global","to":start}]
        }});
        let map = Map::new(&ir, &vm, &[], None)?;
        let detour = Map::new(&ir, &vm, &["North of House".into()], Some(0))?;
        assert_eq!(detour.position(&vm), (start, start as i16));
        let mut probes = 3;
        assert!(
            detour
                .route(&mut vm, behind, 2, &mut probes, &BTreeSet::new(), |_, _| {
                    true
                })?
                .is_none()
        );
        assert!(
            detour
                .route(&mut vm, north, 1, &mut probes, &BTreeSet::new(), |_, _| {
                    true
                })?
                .is_some()
        );
        assert!(Map::new(&ir, &vm, &[], Some(240)).is_err());
        assert!(Map::new(&ir, &vm, &["Unknown room".into()], None).is_err());
        let (memory, pc) = (vm.memory().to_vec(), vm.pc());
        let mut budget = 5;
        assert_eq!(
            map.route(&mut vm, start, 0, &mut budget, &BTreeSet::new(), |_, _| {
                true
            })?,
            Some(vec![])
        );
        assert_eq!(
            map.route(&mut vm, behind, 1, &mut budget, &BTreeSet::new(), |_, _| {
                true
            })?,
            None
        );
        assert_eq!(budget, 4);
        assert_eq!(
            map.route(
                &mut vm,
                behind,
                2,
                &mut budget,
                &BTreeSet::new(),
                |v, _| room(v) != north
            )?,
            None
        );
        assert_eq!(budget, 3);
        assert_eq!(
            map.route(&mut vm, behind, 2, &mut budget, &BTreeSet::new(), |_, _| {
                true
            })?
            .unwrap(),
            ["n", "e"]
        );
        assert_eq!(budget, 1);
        assert!(
            map.route(&mut vm, behind, 2, &mut budget, &BTreeSet::new(), |_, _| {
                true
            })?
            .is_none()
        );
        assert_eq!(budget, 0);
        assert_eq!(vm.memory(), memory);
        assert_eq!(vm.pc(), pc);

        let mut partial = ir;
        partial["exits"]["extent"] = json!("partial");
        partial["exits"]["exits"][0]["direction"] = json!(2);
        partial["exits"]["exits"][1]["direction"] = json!(2);
        let fallback = Map::new(&partial, &vm, &[], None)?;
        let mut probes = vm.game.directions.len();
        assert_eq!(
            fallback
                .route(&mut vm, north, 1, &mut probes, &BTreeSet::new(), |_, _| {
                    true
                })?
                .unwrap(),
            ["n"]
        );
        assert_eq!(vm.memory(), memory);
        vm.line("n")?;
        vm.run(&BTreeSet::new())?;
        assert_eq!(room(&vm), north);
        Ok(())
    }
}

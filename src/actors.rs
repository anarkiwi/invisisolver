//! Directed commands for Suspended's V3 object layout.
use crate::{Vm, entry, grammar::properties, novelty::World};
use anyhow::{Result, ensure};
use std::collections::HashMap;

const ROBOT: u8 = 7;
const DESCRIPTIONS: u8 = 9;
const SYNONYMS: u8 = 16;

fn property(mem: &[u8], id: u8, key: u8) -> Option<&[u8]> {
    properties(mem, entry(mem, id))
        .find(|(n, _)| *n == key)
        .map(|(_, data)| data)
}

fn synonyms(mem: &[u8], id: u8) -> impl Iterator<Item = usize> + '_ {
    property(mem, id, SYNONYMS)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| usize::from(u16::from_be_bytes(*w)))
}

pub fn active(mem: &[u8], id: u8) -> bool {
    property(mem, id, ROBOT).is_some() && property(mem, id, DESCRIPTIONS).is_some()
}

pub fn matches(mem: &[u8], vm: &Vm, id: u8, name: &str) -> bool {
    if property(mem, id, ROBOT).is_some() && !active(mem, id) {
        return false;
    }
    vm.get_object_name(id.into()).eq_ignore_ascii_case(name)
        || vm
            .entries()
            .get(&name.to_ascii_lowercase())
            .is_some_and(|addr| synonyms(mem, id).any(|a| a == *addr))
}

pub struct Actors {
    pub(crate) actors: Vec<(u8, String)>,
    pub(crate) nouns: Vec<Vec<String>>,
    pub(crate) directions: HashMap<u8, String>,
    verbs: Vec<&'static str>,
}

impl Actors {
    pub fn parse(story: &[u8], vm: &Vm) -> Result<Self> {
        let count = (World::read(story)?.objects.len() / 9) as u8;
        let mut directions = HashMap::<u8, String>::new();
        let mut words = HashMap::new();
        for (name, &at) in vm.entries() {
            let flags = story[at + 4];
            if flags & 16 != 0 {
                let code = story[at + 5 + usize::from(flags & 3 != 3)];
                if directions
                    .get(&code)
                    .is_none_or(|prev| (name.len(), name) < (prev.len(), prev))
                {
                    directions.insert(code, name.clone());
                }
            }
            if flags & 128 != 0 {
                words.insert(at, name);
            }
        }
        let mut actors = Vec::new();
        let mut nouns = vec![Vec::new()];
        for id in 1..=count {
            let names: Vec<_> = synonyms(story, id)
                .filter_map(|a| words.get(&a).copied().cloned())
                .collect();
            if active(story, id) {
                let name = vm.get_object_name(id.into()).to_ascii_lowercase();
                if names.contains(&name) {
                    actors.push((id, name));
                }
            }
            nouns.push(names);
        }
        ensure!(
            !actors.is_empty() && !directions.is_empty(),
            "missing addressable actors or directions"
        );
        let verbs = ["get", "open", "close", "push", "repair", "examine"]
            .into_iter()
            .filter(|&v| vm.entries().contains_key(v))
            .collect();
        Ok(Self {
            actors,
            nouns,
            directions,
            verbs,
        })
    }

    pub fn actions(&self, mem: &[u8]) -> Vec<String> {
        let mut commands = Vec::new();
        for (actor, name) in &self.actors {
            let room = mem[entry(mem, *actor) + 4];
            if room == 0 {
                continue;
            }
            for (prop, _) in properties(mem, entry(mem, room)) {
                if let Some(dir) = self.directions.get(&prop) {
                    commands.push(format!("{name},{dir}"));
                }
            }
            let mut scope = Vec::new();
            let mut counts = HashMap::new();
            for (id, names) in self.nouns.iter().enumerate().skip(1) {
                if names.is_empty() || id == *actor as usize {
                    continue;
                }
                let mut parent = mem[entry(mem, id as u8) + 4];
                for _ in 0..self.nouns.len() {
                    if parent == 0 {
                        break;
                    }
                    if parent == room || parent == *actor {
                        scope.push((parent == *actor, names));
                        for noun in names {
                            *counts.entry(noun).or_insert(0usize) += 1;
                        }
                        break;
                    }
                    parent = mem[entry(mem, parent) + 4];
                }
            }
            for (held, names) in scope {
                let noun = names.iter().find(|n| counts[n] == 1).unwrap_or(&names[0]);
                if held {
                    commands.push(format!("{name},drop {noun}"));
                }
                for verb in &self.verbs {
                    if !held || *verb != "get" {
                        commands.push(format!("{name},{verb} {noun}"));
                    }
                }
            }
        }
        commands.sort_unstable();
        commands.dedup();
        commands
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guided_pickup() {
        let story = std::fs::read("target/suspended.z3").unwrap();
        let mut vm = crate::machine(&story, 1);
        let actors = Actors::parse(&story, &vm).unwrap();
        assert_eq!(actors.actors.len(), 6);
        let find = |name| {
            (1..actors.nouns.len() as u8)
                .find(|&id| matches(&story, &vm, id, name))
                .unwrap()
        };
        let robot = find("Poet");
        let chip = find("tres");
        let target = find("Main Supply Room");
        vm.step().unwrap();
        for action in ["poet,w", "poet,w", "poet,get tres"] {
            assert!(
                actors
                    .actions(&vm.prompt().memory)
                    .iter()
                    .any(|s| s == action)
            );
            vm.handle_input(action.to_owned());
            vm.step().unwrap();
        }
        let mem = vm.prompt().memory;
        assert_eq!(mem[entry(&mem, robot) + 4], target);
        assert_eq!(mem[entry(&mem, chip) + 4], robot);
        assert!(actors.actions(&mem).contains(&"poet,drop tres".into()));
    }
}

use crate::{Vm, grammar::properties, novelty::World};
use crate::{entry, parent};
use anyhow::{Context, Result, ensure};

#[derive(Default, Hash, Eq, PartialEq)]
pub struct Progress {
    pub deposited: Vec<u8>,
    held: Vec<u8>,
    value: usize,
    lit: bool,
    pub damaged: bool,
}

impl Progress {
    pub fn rank(&self) -> (usize, usize) {
        (self.value, self.deposited.len())
    }
}

const TVALUE: u8 = 12;

pub struct Treasures {
    pub(crate) case: u8,
    player: u8,
    pub items: Vec<u8>,
    placed: Vec<u8>,
}

fn value(mem: &[u8], id: u8) -> usize {
    properties(mem, entry(mem, id))
        .find(|(key, _)| *key == TVALUE)
        .map_or(0, |(_, bytes)| {
            bytes.iter().fold(0, |v, b| v * 256 + usize::from(*b))
        })
}

impl Treasures {
    pub fn parse(story: &[u8], vm: &Vm) -> Result<Self> {
        let count = World::read(story)?.objects.len() / 9;
        let player = vm.find_yourself().context("missing player")? as u8;
        let ids = 1..=count as u8;
        let case = ids
            .clone()
            .find(|&id| vm.get_object_name(id.into()) == "trophy case")
            .context("missing trophy case")?;
        // The sword uses an initially zero TVALUE as a mutable glow indicator.
        let items: Vec<_> = ids.filter(|&id| value(story, id) > 0).collect();
        ensure!(!items.is_empty(), "no positive TVALUE properties");
        Ok(Self {
            case,
            player,
            placed: items
                .iter()
                .copied()
                .filter(|&id| parent(story, id) != 0)
                .collect(),
            items,
        })
    }

    /// OTVAL-FROB adds TVALUE for direct children only.
    pub fn progress(&self, mem: &[u8], mask: u32) -> Progress {
        let mut result = Progress {
            lit: mask != 0 && crate::inventory_flags(mem, self.player) & mask != 0,
            damaged: self
                .placed
                .iter()
                .any(|&id| parent(mem, id) == 0 || value(mem, id) == 0),
            ..Default::default()
        };
        for &id in &self.items {
            let dest = match parent(mem, id) {
                p if p == self.case => &mut result.deposited,
                p if p == self.player => &mut result.held,
                _ => continue,
            };
            let points = value(mem, id);
            if points > 0 {
                dest.push(id);
                result.value += points;
            }
        }
        result
    }

    pub fn carried(&self, mem: &[u8]) -> Vec<u8> {
        self.items
            .iter()
            .copied()
            .filter(|&id| {
                let mut p = parent(mem, id);
                for _ in 0..u8::MAX {
                    if p == self.player {
                        return value(mem, id) > 0;
                    }
                    if p == 0 {
                        break;
                    }
                    p = parent(mem, p);
                }
                false
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deposit_goal_is_checked_during_replay() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        assert!(crate::Goal::parse("deposit=0").is_err());
        let goal = || crate::Goal::parse("deposit=1").unwrap();
        let actions = [
            "--iw1",
            "d",
            "e",
            "get egg",
            "n",
            "open case",
            "open window",
            "put egg in case",
            "s",
            "u",
            "w",
        ]
        .map(String::from);
        assert!(crate::solve(&story, goal(), 11, 1, actions.to_vec()).is_err());
        let path = crate::solve(&story, goal(), 12, 1, actions.into()).unwrap();
        assert_eq!(path.last().unwrap(), "put egg in case");
    }

    #[test]
    #[ignore = "full grammar search runs in release CI"]
    fn autonomous_deposits() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let path = crate::solve(
            &story,
            crate::Goal::parse("deposit=2").unwrap(),
            25,
            123456,
            vec!["--iw1".into(), "--zil".into()],
        )
        .unwrap();
        let mut vm = crate::machine(&story, 1);
        let reading = encrusted_heart::zmachine::Step::ReadLine;
        assert_eq!(vm.step().unwrap(), reading);
        for action in path {
            vm.handle_input(action);
            assert_eq!(vm.step().unwrap(), reading);
        }
        let table = World::read(&story).unwrap();
        let memory = vm.prompt().memory;
        let find = |name: &str| {
            (1..=(table.objects.len() / 9) as u8)
                .find(|&id| vm.get_object_name(id.into()) == name)
                .unwrap()
        };
        let case = find("trophy case");
        for item in ["jewel-encrusted egg", "painting"] {
            assert_eq!(parent(&memory, find(item)), case);
        }
        assert_eq!(vm.get_status().1.split('/').next(), Some("55"));
    }

    #[test]
    #[ignore = "release CI"]
    fn replan_underground() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let run = |seed| {
            crate::solve(
                &story,
                crate::Goal::Deposit(3),
                55,
                seed,
                vec!["--iw1".into(), "--explore".into()],
            )
            .unwrap()
        };
        let planned = run(1);
        assert!(planned.iter().any(|a| a.starts_with("attack ")));
        assert_ne!(planned, run(123456));
    }

    #[test]
    fn nested_inventory_and_case_scoring() {
        let mut story = std::fs::read("target/zork1.z3").unwrap();
        let vm = crate::machine(&story, 1);
        let treasures = Treasures::parse(&story, &vm).unwrap();
        let find = |name: &str| {
            *treasures
                .items
                .iter()
                .find(|&&id| vm.get_object_name(id.into()) == name)
                .unwrap()
        };
        assert_eq!(treasures.items.len(), 21);
        assert!(treasures.progress(&story, 0).deposited.is_empty());
        let egg = find("jewel-encrusted egg");
        let bird = find("golden clockwork canary");
        assert_eq!(parent(&story, bird), egg);
        let holder = entry(&story, egg) + 4;
        story[holder] = treasures.player;
        assert_eq!(treasures.progress(&story, 0).held, [egg]);
        assert!(!treasures.progress(&story, 0).damaged);
        story[holder] = 0;
        assert!(treasures.progress(&story, 0).damaged);
        story[holder] = treasures.player;
        let inventory = treasures.carried(&story);
        assert!(inventory.contains(&egg) && inventory.contains(&bird));
        story[holder] = treasures.case;
        assert!(treasures.carried(&story).is_empty());
        assert_eq!(treasures.progress(&story, 0).deposited, [egg]);
        let painting = find("painting");
        let location = entry(&story, painting);
        story[location + 4] = treasures.case;
        assert!(treasures.progress(&story, 0).deposited.contains(&painting));
        let value = properties(&story, location)
            .find(|(key, _)| *key == TVALUE)
            .unwrap()
            .1;
        let offset = value.as_ptr() as usize - story.as_ptr() as usize;
        let size = value.len();
        story[offset..offset + size].fill(0);
        assert_eq!(treasures.progress(&story, 0).deposited, [egg]);
    }
}

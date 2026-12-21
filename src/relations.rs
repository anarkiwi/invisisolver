use crate::{Vm, actors, novelty::World};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy)]
pub struct Active {
    pub id: u8,
    mask: u32,
}

impl Active {
    pub fn holds(self, mem: &[u8]) -> bool {
        let at = crate::entry(mem, self.id);
        u32::from_be_bytes(mem[at..at + 4].try_into().unwrap()) & self.mask != 0
    }
}

pub struct Relations {
    pub active: Vec<Active>,
    pub(crate) targets: Vec<(u8, u8)>,
    carriers: [bool; 256],
}

impl Relations {
    pub fn parse(spec: &str, story: &[u8], vm: &Vm, robots: bool) -> Result<Self> {
        let count = (World::read(story)?.objects.len() / 9) as u8;
        let resolve = |name: &str| -> Result<u8> {
            let name = name.trim();
            ensure!(!name.is_empty(), "missing object name");
            let mut ids = (1..=count).filter(|&id| {
                if robots {
                    actors::matches(story, vm, id, name)
                } else {
                    vm.get_object_name(id.into()).eq_ignore_ascii_case(name)
                }
            });
            let id = ids
                .next()
                .with_context(|| format!("unknown object {name}"))?;
            ensure!(ids.next().is_none(), "ambiguous object {name}");
            Ok(id)
        };
        let mut targets = Vec::new();
        let mut active = Vec::new();
        let player = if !robots && spec.contains('(') {
            crate::causal::player(story, vm)?
        } else {
            vm.find_yourself().map(|id| id as u8)
        };
        for pair in spec.split(';') {
            let predicate = |kind: &str| pair.strip_prefix(kind)?.strip_suffix(')');
            if let Some(name) = predicate("on(") {
                let id = resolve(name)?;
                let mask = crate::grammar::Grammar::parse(story, vm.entries())?.on_mask;
                ensure!(mask != 0, "no activation attribute in grammar");
                active.push(Active { id, mask });
                continue;
            }
            let (child, parent) = if let Some(name) = predicate("carry(") {
                (resolve(name)?, player.context("no player object")?)
            } else if let Some(name) = predicate("at(") {
                (player.context("no player object")?, resolve(name)?)
            } else {
                let (a, b) = pair
                    .split_once(':')
                    .context("expected object:parent, carry(...), at(...) or on(...)")?;
                (resolve(a)?, resolve(b)?)
            };
            ensure!(
                child != parent && !targets.iter().any(|&(id, _)| id == child),
                "invalid or repeated child"
            );
            targets.push((child, parent));
        }
        let mut carriers = [false; 256];
        if robots {
            for id in 1..=count {
                carriers[id as usize] = actors::active(story, id);
            }
        } else if let Some(player) = player {
            carriers[player as usize] = true;
        }
        Ok(Self {
            targets,
            carriers,
            active,
        })
    }

    pub fn rank(&self, mem: &[u8]) -> (usize, usize) {
        let mut matched = self.active.iter().filter(|a| a.holds(mem)).count();
        let mut held = 0;
        for &(child, dest) in &self.targets {
            let p = crate::parent(mem, child);
            matched += usize::from(p == dest);
            held += usize::from(self.carriers[p as usize]);
        }
        (matched, held)
    }

    pub fn positions(&self, mem: &[u8]) -> Vec<u8> {
        self.targets
            .iter()
            .flat_map(|&(child, _)| {
                let p = crate::parent(mem, child);
                [
                    p,
                    if self.carriers[p as usize] {
                        crate::parent(mem, p)
                    } else {
                        0
                    },
                ]
            })
            .chain(self.active.iter().map(|a| u8::from(a.holds(mem))))
            .collect()
    }

    pub fn satisfied(&self, mem: &[u8]) -> bool {
        self.active.iter().all(|a| a.holds(mem))
            && self
                .targets
                .iter()
                .all(|&(child, parent)| crate::parent(mem, child) == parent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_goal_names() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let vm = crate::machine(&story, 1);
        let parse = |spec| Relations::parse(spec, &story, &vm, false);
        assert!(parse("trophy case:Living Room").unwrap().satisfied(&story));
        for invalid in [
            "",
            ":Living Room",
            "unknown:Living Room",
            "Maze:Living Room",
            "Living Room:Living Room",
            "trophy case:Living Room;trophy case:Kitchen",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    #[ignore = "release CI"]
    fn two_robot_pickup() {
        let story = std::fs::read("target/suspended.z3").unwrap();
        let path = crate::solve(
            &story,
            crate::Goal::parse("in=tres:Poet;quart:Sensa").unwrap(),
            6,
            1,
            vec!["--actors".into(), "--iw1".into()],
        )
        .unwrap();
        for command in ["poet,get tres", "sensa,get quart"] {
            assert!(path.iter().any(|a| a == command));
        }
    }
}

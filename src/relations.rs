use crate::{Vm, actors, novelty::World};
use anyhow::{Context, Result, ensure};

pub struct Relations {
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
        for pair in spec.split(';') {
            let (child, parent) = pair.split_once(':').context("expected in=object:parent")?;
            let child = resolve(child)?;
            let parent = resolve(parent)?;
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
        } else if let Some(player) = vm.find_yourself() {
            carriers[player as usize] = true;
        }
        Ok(Self { targets, carriers })
    }

    pub fn rank(&self, mem: &[u8]) -> (usize, usize) {
        let mut matched = 0;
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
            .collect()
    }

    pub fn satisfied(&self, mem: &[u8]) -> bool {
        self.targets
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

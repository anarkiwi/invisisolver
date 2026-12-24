use crate::{Vm, actors, novelty::World};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Attribute {
    pub id: u8,
    pub mask: u32,
    pub set: bool,
}

impl Attribute {
    pub fn holds(self, mem: &[u8]) -> bool {
        let at = crate::entry(mem, self.id);
        (u32::from_be_bytes(mem[at..at + 4].try_into().unwrap()) & self.mask != 0) == self.set
    }
}

pub struct Relations {
    pub attributes: Vec<Attribute>,
    pub(crate) targets: Vec<(u8, u8)>,
    carriers: [bool; 256],
}

/// Find the object with a name, or with the number after #.
pub(crate) fn resolve(name: &str, story: &[u8], vm: &Vm, robots: bool) -> Result<u8> {
    let count = (World::read(story)?.objects.len() / 9) as u8;
    let name = name.trim();
    ensure!(!name.is_empty(), "missing object name");
    if let Some(id) = name.strip_prefix('#') {
        let id = id.parse().context("expected an object number")?;
        ensure!((1..=count).contains(&id), "unknown object {name}");
        return Ok(id);
    }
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
    if ids.next().is_none() {
        return Ok(id);
    }
    ensure!(!robots, "ambiguous object {name}");
    let mut exact = (1..=count).filter(|&id| vm.get_object_name(id.into()) == name);
    let id = exact
        .next()
        .with_context(|| format!("ambiguous object {name}"))?;
    ensure!(exact.next().is_none(), "ambiguous object {name}");
    Ok(id)
}

impl Relations {
    pub fn parse(spec: &str, story: &[u8], vm: &Vm, robots: bool) -> Result<Self> {
        let count = (World::read(story)?.objects.len() / 9) as u8;
        let resolve = |name: &str| resolve(name, story, vm, robots);
        let mut targets = Vec::new();
        let mut links = [0u8; 256];
        let mut attributes = Vec::new();
        let player = if !robots && spec.contains('(') {
            crate::causal::player(story, vm)?
        } else {
            vm.find_yourself().map(|id| id as u8)
        };
        let mut open_mask = None;
        for pair in spec.split(';') {
            let predicate = |kind: &str| pair.strip_prefix(kind)?.strip_suffix(')');
            if let Some(name) = predicate("on(")
                .or_else(|| predicate("open("))
                .or_else(|| predicate("closed("))
            {
                let id = resolve(name)?;
                let mask = if pair.starts_with("on(") {
                    crate::grammar::Grammar::parse(story, vm.entries())?.on_mask
                } else {
                    if open_mask.is_none() {
                        open_mask = crate::causal::open_mask(story, vm)?;
                    }
                    open_mask.context("no unique open/close attribute")?
                };
                ensure!(mask != 0, "no activation attribute in grammar");
                let goal = Attribute {
                    id,
                    mask,
                    set: !pair.starts_with("closed("),
                };
                ensure!(
                    !attributes
                        .iter()
                        .any(|a: &Attribute| a.id == id && a.mask == mask && a.set != goal.set),
                    "conflicting attribute goals"
                );
                attributes.push(goal);
                continue;
            }
            let (child, parent) = if let Some(name) = predicate("carry(") {
                (resolve(name)?, player.context("no player object")?)
            } else if let Some(name) = predicate("at(") {
                (player.context("no player object")?, resolve(name)?)
            } else {
                let (a, b) = pair
                    .split_once(':')
                    .context("expected object:parent, carry(...), at(...), on(...), open(...) or closed(...)")?;
                (resolve(a)?, resolve(b)?)
            };
            ensure!(links[child as usize] == 0, "invalid or repeated child");
            links[child as usize] = parent;
            let mut container = parent;
            while container != 0 {
                ensure!(container != child, "cyclic containment goals");
                container = links[container as usize];
            }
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
            attributes,
        })
    }

    pub fn rank(&self, mem: &[u8]) -> (usize, usize) {
        let mut matched = self.attributes.iter().filter(|a| a.holds(mem)).count();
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
            .chain(self.attributes.iter().map(|a| u8::from(a.holds(mem))))
            .collect()
    }

    pub fn satisfied(&self, mem: &[u8]) -> bool {
        self.attributes.iter().all(|a| a.holds(mem))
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
    fn case_distinguishes_names() -> Result<()> {
        let story = std::fs::read("target/planetfall.z3")?;
        let vm = crate::machine(&story, 1);
        let parse = |s| Relations::parse(s, &story, &vm, false);
        assert!(parse("safety web:Escape Pod")?.satisfied(&story));
        assert!(!parse("safety web:escape pod")?.satisfied(&story));
        assert!(parse("safety web:ESCAPE POD").is_err());
        Ok(())
    }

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
            "open(small mailbox);closed(small mailbox)",
            "trophy case:small mailbox;small mailbox:trophy case",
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

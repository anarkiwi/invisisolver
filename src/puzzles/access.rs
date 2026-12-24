//! Live room reachability and backward chaining from blocked crossings.
use super::{Fact, Generator, Task, World, parent};
use serde::Deserialize;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashSet},
};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Test {
    Zero,
    EqAny,
    SignedGt,
    SignedLt,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Guard {
    Attribute(u8, u8, bool),
    Global(u8, Test, Vec<u16>, bool),
}

impl Guard {
    fn valid(&self, count: usize) -> bool {
        match self {
            Self::Attribute(o, b, v) => Fact::Attribute(*o, *b, *v).valid(count),
            Self::Global(s, t, args, _) => {
                *s < 240
                    && match t {
                        Test::Zero => args.is_empty(),
                        Test::EqAny => !args.is_empty(),
                        _ => args.len() == 1,
                    }
            }
        }
    }

    fn holds(&self, mem: &[u8]) -> bool {
        match self {
            Self::Attribute(o, b, v) => Fact::Attribute(*o, *b, *v).holds(mem),
            Self::Global(s, t, args, expected) => {
                let at = usize::from(u16::from_be_bytes([mem[12], mem[13]])) + 2 * usize::from(*s);
                let value = u16::from_be_bytes([mem[at], mem[at + 1]]);
                let actual = match t {
                    Test::Zero => value == 0,
                    Test::EqAny => args.contains(&value),
                    Test::SignedGt => (value as i16) > (args[0] as i16),
                    Test::SignedLt => (value as i16) < (args[0] as i16),
                };
                actual == *expected
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    to: u8,
    direction: u8,
    door: Option<u8>,
    unknown: bool,
    guards: Vec<Guard>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Map {
    edges: BTreeMap<u8, Vec<Edge>>,
    requires: BTreeMap<u8, Vec<u8>>,
}

#[derive(Default)]
struct Route<'a> {
    incoming: Vec<(u8, &'a Edge, bool)>,
}

impl Map {
    pub(super) fn valid(&self, count: usize) -> bool {
        let valid = |id: u8| id != 0 && usize::from(id) <= count;
        self.edges.iter().all(|(&id, edges)| {
            valid(id)
                && edges.iter().all(|edge| {
                    self.edges.contains_key(&edge.to)
                        && edge.door.is_none_or(valid)
                        && (1..32).contains(&edge.direction)
                        && edge.guards.iter().all(|g| g.valid(count))
                })
        }) && self
            .requires
            .iter()
            .all(|(&id, items)| valid(id) && items.iter().copied().all(valid))
    }

    fn routes(&self, mem: &[u8], start: u8) -> [Route<'_>; 256] {
        let mut routes: [Route<'_>; 256] = std::array::from_fn(|_| Route::default());
        let mut costs = [(u16::MAX, u16::MAX); 256];
        costs[start as usize] = (0, 0);
        let mut pending = BinaryHeap::from([Reverse((0, 0, start))]);
        while let Some(Reverse((blocks, hops, room))) = pending.pop() {
            if costs[room as usize] != (blocks, hops) {
                continue;
            }
            let Some(edges) = self.edges.get(&room) else {
                continue;
            };
            for edge in edges {
                let blocked = edge.unknown || !edge.guards.iter().all(|g| g.holds(mem));
                let cost = (blocks + u16::from(blocked), hops + 1);
                let dest = edge.to as usize;
                if cost < costs[dest] {
                    costs[dest] = cost;
                    routes[dest].incoming.clear();
                    pending.push(Reverse((cost.0, cost.1, edge.to)));
                }
                if cost == costs[dest] {
                    routes[dest]
                        .incoming
                        .push((room, edge, blocked && blocks == 0));
                }
            }
        }
        routes
    }

    fn location(&self, mem: &[u8], mut id: u8) -> Option<u8> {
        for _ in 0..256 {
            if id == 0 {
                break;
            }
            if self.edges.contains_key(&id) {
                return Some(id);
            }
            id = parent(mem, id);
        }
        None
    }

    fn focus(
        &self,
        mem: &[u8],
        actor: u8,
        start: u8,
        mut needed: Vec<u8>,
    ) -> (HashSet<u8>, HashSet<u8>) {
        let paths = self.routes(mem, start);
        let mut seen = HashSet::new();
        let mut traced = [false; 256];
        let mut directions = HashSet::new();
        let mut local = HashSet::new();
        while let Some(obj) = needed.pop() {
            if !seen.insert(obj) {
                continue;
            }
            if let Some(deps) = self.requires.get(&obj) {
                needed.extend(deps.iter().copied().filter(|&id| parent(mem, id) != actor));
            }
            let Some(room) = self.location(mem, obj) else {
                continue;
            };
            if room == start {
                local.insert(obj);
                let holder = parent(mem, obj);
                if holder != 0 && holder != start && holder != actor {
                    needed.push(holder);
                }
                continue;
            }
            let mut pending = vec![room];
            while let Some(dest) = pending.pop() {
                if std::mem::replace(&mut traced[dest as usize], true) {
                    continue;
                }
                for &(source, edge, barrier) in &paths[dest as usize].incoming {
                    if source == start {
                        directions.insert(edge.direction);
                    } else {
                        pending.push(source);
                    }
                    if barrier && let Some(door) = edge.door {
                        if source == start {
                            local.insert(door);
                        }
                        if let Some(deps) = self.requires.get(&door) {
                            needed.extend(
                                deps.iter().copied().filter(|&id| parent(mem, id) != actor),
                            );
                        }
                    }
                }
            }
        }
        (directions, local)
    }

    pub(super) fn preferred(
        &self,
        task: &Task,
        generator: &Generator,
        mem: &[u8],
        mask: u64,
        options: &[String],
    ) -> anyhow::Result<HashSet<String>> {
        let world = World::read(mem)?;
        let mut result = HashSet::new();
        let mut select = |actor: u8,
                          prefix: &str,
                          nouns: &[Vec<String>],
                          direction: &dyn Fn(u8) -> Option<String>| {
            let Some(start) = self.location(mem, actor) else {
                return;
            };
            let mut needed = Vec::new();
            for (i, group) in task.goals.values().enumerate() {
                if mask & (1 << i) != 0 {
                    continue;
                }
                for fact in group.iter().filter(|f| !f.holds(mem)) {
                    match *fact {
                        Fact::Parent(id, to) if id == actor || parent(mem, id) == actor => {
                            needed.push(to)
                        }
                        Fact::Parent(id, to)
                            if generator.actors.as_ref().is_none_or(|a| {
                                to == actor || !a.actors.iter().any(|(other, _)| *other == to)
                            }) =>
                        {
                            needed.push(id)
                        }
                        Fact::Attribute(id, ..) => needed.push(id),
                        _ => {}
                    }
                }
            }
            let (dirs, local) = self.focus(mem, actor, start, needed);
            let moves: HashSet<_> = dirs.into_iter().filter_map(direction).collect();
            let words: HashSet<_> = local
                .iter()
                .flat_map(|id| &nouns[*id as usize])
                .map(String::as_str)
                .collect();
            let unload = task.inference.as_ref().is_some_and(|rules| {
                rules
                    .loads
                    .iter()
                    .any(|l| l.actor == actor && l.deficit(mem, &world).is_some_and(|d| d > 0))
            });
            for command in options {
                let Some(cmd) = command.strip_prefix(prefix) else {
                    continue;
                };
                let mut tokens = cmd.split_whitespace();
                let verb = tokens.next().unwrap_or_default();
                if moves.contains(cmd)
                    || (verb == "drop" && unload)
                    || (verb != "drop" && tokens.any(|w| words.contains(w)))
                {
                    result.insert(command.clone());
                }
            }
        };
        if let Some(actors) = &generator.actors {
            for (actor, name) in &actors.actors {
                select(*actor, &format!("{name},"), &actors.nouns, &|id| {
                    actors.directions.get(&id).cloned()
                });
            }
        } else if let (Some(actor), Some(grammar)) = (generator.expedition, &generator.grammar) {
            select(actor, "", &grammar.nouns, &|id| {
                grammar.direction(id).cloned()
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detour_and_live_gate() {
        let map:Map=serde_json::from_value(json!({
            "edges":{
              "1":[{"to":2,"direction":31,"unknown":false,"door":4,"guards":[{"global":[0,"zero",[],false]}]},
                   {"to":3,"direction":30,"unknown":false,"guards":[]}],
              "2":[],
              "3":[{"to":2,"direction":28,"unknown":false,"guards":[]}]
            },
            "requires":{"4":[5],"5":[6],"6":[4]}
        })).unwrap();
        assert!(map.valid(6));
        assert!(!map.valid(5));
        let mut mem = [0u8; 256];
        mem[13] = 64;
        assert_eq!(map.focus(&mem, 7, 1, vec![2]).0, HashSet::from([30]));
        mem[65] = 1;
        assert_eq!(map.focus(&mem, 7, 1, vec![2]).0, HashSet::from([31]));
        mem[65] = 0;
        let mut blocked = map;
        blocked.edges.get_mut(&3).unwrap().clear();
        mem[crate::entry(&mem, 5) + 4] = 3;
        mem[crate::entry(&mem, 6) + 4] = 1;
        let (dirs, needed) = blocked.focus(&mem, 7, 1, vec![2]);
        assert_eq!(dirs, HashSet::from([30, 31]));
        assert!(needed.contains(&4) && needed.contains(&6));
    }

    #[test]
    fn parallel_approaches_survive_a_shared_suffix() {
        let map: Map = serde_json::from_value(json!({
            "edges":{
              "1":[{"to":2,"direction":31,"unknown":false,"guards":[]},
                   {"to":3,"direction":28,"unknown":false,"guards":[]}],
              "2":[{"to":4,"direction":24,"unknown":false,"guards":[]}],
              "3":[{"to":4,"direction":29,"unknown":false,"guards":[]}],
              "4":[{"to":5,"direction":24,"unknown":false,"guards":[]}],
              "5":[]
            },
            "requires":{}
        }))
        .unwrap();
        assert_eq!(map.focus(&[], 6, 1, vec![5]).0, HashSet::from([28, 31]));
    }

    #[test]
    fn signed_and_alternative_tests() {
        let mut mem = [0u8; 66];
        mem[13] = 64;
        mem[64..].copy_from_slice(&65535u16.to_be_bytes());
        assert!(Guard::Global(0, Test::SignedLt, vec![0], true).holds(&mem));
        assert!(!Guard::Global(0, Test::SignedGt, vec![1], true).holds(&mem));
        assert!(Guard::Global(0, Test::EqAny, vec![2, 65535], true).holds(&mem));
        assert!(!Guard::Global(0, Test::SignedLt, vec![], true).valid(6));
    }
}

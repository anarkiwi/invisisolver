//! Object roles and exits that typed predicates and scripted travel rely on.
use super::{
    Program, calls,
    world::{Passage, Roles, World},
    writers,
};
use crate::{Vm, syntax};
use anyhow::Result;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, LazyLock, Mutex},
};

/// One way out of a room, with the words that name it.
#[derive(Clone, Debug)]
pub(crate) struct Exit {
    pub room: u8,
    pub word: String,
    pub to: Vec<u8>,
    pub global: Option<u8>,
    pub door: Option<u8>,
    /// A routine picks the destination.
    pub computed: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    /// Global holding the object that acts.
    pub player: Option<u8>,
    pub open: Vec<u32>,
    pub on: Vec<u32>,
    pub exits: Vec<Exit>,
}

type Cache = Mutex<HashMap<[u8; 32], Arc<Model>>>;
static CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);

/// Flags that one group of actions sets on its direct object and another clears.
fn toggled(
    functions: &Program,
    tables: &syntax::Tables,
    roles: &Roles,
    set: &[&str],
    clear: &[&str],
) -> Vec<u32> {
    let flags = |phrases: &[&str], value: bool| -> BTreeSet<u32> {
        let named = |names: Option<&Vec<&str>>, word: &str| {
            names.is_some_and(|n| n.iter().any(|n| *n == &word[..word.len().min(6)]))
        };
        tables
            .rows
            .iter()
            .filter(|(verb, row)| {
                row[0] == 1
                    && phrases.iter().any(|phrase| {
                        let (word, prep) = phrase.split_once(' ').unwrap_or((phrase, ""));
                        named(tables.verbs.get(verb), word)
                            && if prep.is_empty() {
                                row[1] == 0
                            } else {
                                named(tables.preps.get(&row[1]), prep)
                            }
                    })
            })
            .flat_map(|(_, row)| writers(functions, tables.actions[usize::from(row[7])], true))
            .filter(|w| w.set == value && roles.direct.contains(&w.slot))
            .map(|w| w.mask)
            .collect()
    };
    let (set, clear) = (flags(set, true), flags(clear, false));
    set.intersection(&clear).copied().collect()
}

impl Model {
    /// The model of a story, computed once per process.
    pub fn of(vm: &Vm, story: &[u8]) -> Result<Arc<Self>> {
        let key = Sha256::digest(story).into();
        let mut cache = CACHE.lock().unwrap();
        if let Some(model) = cache.get(&key) {
            return Ok(model.clone());
        }
        let model = Arc::new(Self::new(vm, story)?);
        cache.insert(key, model.clone());
        Ok(model)
    }

    pub fn new(vm: &Vm, story: &[u8]) -> Result<Self> {
        let tables = syntax::parse(story, vm.entries())?;
        let mut roots: BTreeSet<_> = tables
            .actions
            .iter()
            .chain(&tables.before)
            .copied()
            .collect();
        roots.remove(&0);
        let layout = calls::Layout::new(vm, story, Some(&tables));
        let (functions, _, graph) = calls::close(vm, story, &layout, roots)?;
        let mut resolver = calls::Resolver::new(&functions, &layout, &graph);
        Ok(resolver.stable(|r| {
            let roles = Roles::new(&functions, r);
            let world = World {
                functions: &functions,
                resolver: r,
                tables: Some(&tables),
                roles: &roles,
            };
            let exits = world.exits().flat_map(|(room, number, passage)| {
                let computed = matches!(passage, Passage::Routine { .. });
                let (to, global, door) = match passage {
                    Passage::Open { to } => (vec![to], None, None),
                    Passage::Flag { to, global } => (vec![to], Some(global), None),
                    Passage::Door { to, door } => (vec![to], None, Some(door)),
                    Passage::Routine { routine } => (world.returned(routine), None, None),
                    Passage::Blocked { .. } => (vec![], None, None),
                };
                let word = tables.directions[&number][0].to_owned();
                (!to.is_empty()).then_some(Exit {
                    room,
                    word,
                    to,
                    global,
                    door,
                    computed,
                })
            });
            Self {
                player: (roles.actor.len() == 1).then(|| *roles.actor.first().unwrap()),
                open: toggled(&functions, &tables, &roles, &["open"], &["close", "shut"]),
                on: toggled(
                    &functions,
                    &tables,
                    &roles,
                    &["turn on", "switch on", "light", "activate"],
                    &[
                        "turn off",
                        "switch off",
                        "douse",
                        "extinguish",
                        "deactivate",
                    ],
                ),
                exits: exits.collect(),
            }
        }))
    }

    pub fn report(&self) -> Value {
        let bits = |m: &[u32]| m.iter().map(|m| m.leading_zeros()).collect::<Vec<_>>();
        let rooms: BTreeMap<_, usize> = self.exits.iter().fold(BTreeMap::new(), |mut n, e| {
            *n.entry(e.room).or_default() += 1;
            n
        });
        json!({"player":self.player,"open":bits(&self.open),"on":bits(&self.on),"rooms":rooms.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{goal, relations};
    use std::fs;

    #[test]
    #[ignore = "requires fixtures"]
    fn recovers_roles_and_exits() -> Result<()> {
        for (name, room, word, to) in [
            ("zork1", "West of House", "north", "North of House"),
            ("zork3", "Endless Stair", "south", "Junction"),
        ] {
            let story = fs::read(format!("target/{name}.z3"))?;
            let vm = goal::boot(&story, 1);
            let model = Model::of(&vm, &story)?;
            let id = |name| relations::resolve(name, &story, &vm, false);
            assert!(model.player.is_some());
            assert_eq!((model.open.len(), model.on.len()), (1, 1), "{name}");
            let (room, to) = (id(room)?, id(to)?);
            let exit = model.exits.iter().find(|e| e.room == room && e.to == [to]);
            assert_eq!(exit.map(|e| &e.word[..1]), Some(&word[..1]), "{name}");
            assert_eq!(model.report()["on"].as_array().unwrap().len(), 1);
        }
        Ok(())
    }
}

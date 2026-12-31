//! Link an actor-dependent pickup refusal to the movable support that resolves it.
use super::super::timer::{origin, slot};
use super::*;
use crate::parser::{Intent, Syntax};

#[derive(Clone, Copy)]
struct Reach {
    holder: u16,
    slot: u8,
    property: u8,
}

pub(super) struct Access {
    reach: Reach,
    support: u16,
    fetch: usize,
    release: usize,
    mount: usize,
    take: usize,
}

fn property(body: &[Value], site: &Value, actor: u64) -> Option<u8> {
    let read = origin(body, &site["origins"][1])?;
    (read["op"] == "get_prop" && read["operands"][0]["variable"] == actor).then_some(())?;
    literal(&read["operands"][1])?.try_into().ok()
}

fn refusal(body: &[Value], actor: u64, direct: u64) -> Option<Reach> {
    body.iter().filter(|s| s["op"] == "rtrue").find_map(|site| {
        let holder = guards(body, site).find_map(|(g, when)| {
            (when && g["op"] == "jin" && g["operands"][0]["variable"] == direct).then_some(())?;
            u16::try_from(literal(&g["operands"][1])?).ok()
        })?;
        guards(body, site).find_map(|(g, when)| {
            (!when && g["op"] == "je" && rows(&g["operands"]).len() == 2).then_some(())?;
            Some(Reach {
                holder,
                slot: slot(&g["operands"][0])?,
                property: property(body, g, actor)?,
            })
        })
    })
}

impl Reach {
    fn mount(
        &self,
        code: &Code,
        syntax: &Syntax,
        actor: u64,
        room: u8,
        support: u16,
    ) -> Option<String> {
        let body = code.handler(support.into())?;
        body.iter().find_map(|site| {
            if site["op"] != "store"
                || literal(&site["operands"][0]) != Some(u64::from(self.slot) + 16)
                || property(body, site, actor)? != self.property
                || !guards(body, site).any(|(g, w)| {
                    w && g["op"] == "jin"
                        && literal(&g["operands"][0]) == Some(support.into())
                        && slot(&g["operands"][1]) == Some(room)
                })
            {
                return None;
            }
            code.actions(body, site).into_iter().find_map(|action| {
                syntax
                    .candidates(Intent {
                        actor: None,
                        action: action.try_into().ok()?,
                        direct: support,
                        indirect: 0,
                    })
                    .into_iter()
                    .next()
            })
        })
    }
}

impl World {
    pub(in crate::plan::ir) fn bind_elevation(&mut self, code: &Code, vm: &Vm, syntax: &Syntax) {
        self.elevated_items(code, vm.memory(), vm.game.objects(), syntax);
    }

    fn elevated_items(&mut self, code: &Code, mem: &[u8], count: u16, syntax: &Syntax) {
        let (Some(actor), Some(direct), Some(room)) = (
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
            self.transport.room,
        ) else {
            return;
        };
        let Some(drop) = release_verb(code, actor, direct) else {
            return;
        };
        let name = |id| syntax.distinct(id).or_else(|| noun(code, id));
        for row in code.unary() {
            let Some(body) = row["preaction"]["address"]
                .as_u64()
                .and_then(|id| code.bodies.get(&id))
            else {
                continue;
            };
            let (Some(reach), Some(get), Some(handler)) = (
                refusal(body, actor, direct),
                aliases(row).next(),
                handler(code, row),
            ) else {
                continue;
            };
            let helpers = handler
                .iter()
                .flat_map(|s| rows(&s["call"]["targets"]))
                .filter_map(|id| code.bodies.get(&id.as_u64()?).copied());
            if reach.holder == 0
                || reach.holder > count
                || !std::iter::once(handler)
                    .chain(helpers)
                    .any(|body| moves(body, direct, actor).next().is_some())
            {
                continue;
            }
            for support in 1..=count {
                let Some(mount) = reach.mount(code, syntax, actor, room, support) else {
                    continue;
                };
                let Some(noun) = name(support) else { continue };
                let mount = self.word(mount);
                let fetch = self.word(format!("{get} {noun}"));
                let release = self.word(format!("{drop} {noun}"));
                for item in (1..=count).filter(|&i| objects::parent(mem, i) == reach.holder) {
                    let Some(noun) = name(item) else { continue };
                    let take = self.word(format!("{get} {noun}"));
                    self.elevation.insert(
                        item,
                        Access {
                            reach,
                            support,
                            fetch,
                            release,
                            mount,
                            take,
                        },
                    );
                }
            }
        }
    }

    pub(crate) fn elevation_offers(
        &self,
        mem: &[u8],
        actor: u16,
        item: u16,
        left: usize,
    ) -> Vec<usize> {
        let Some(plan) = self.elevation.get(&item) else {
            return vec![];
        };
        let Some(who) = self.actors.get(&actor) else {
            return vec![];
        };
        let owner = objects::parent(mem, item);
        let floor = objects::parent(mem, plan.reach.holder);
        let support = objects::parent(mem, plan.support);
        if !self.rooms.contains(&floor) || left == 0 {
            return vec![];
        }
        if owner == actor {
            return (support == floor && objects::parent(mem, actor) == floor)
                .then_some(who.commands[plan.fetch])
                .into_iter()
                .collect();
        }
        if owner != plan.reach.holder {
            return vec![];
        }
        let Some(id) = objects::property(mem, actor, plan.reach.property).filter(|&n| n != 0)
        else {
            return vec![];
        };
        let occupied = goal::global(mem, plan.reach.slot);
        let (dest, cargo, action, remaining) = if support == actor {
            (floor, plan.support, plan.release, 4)
        } else if support != floor {
            (support, 0, plan.fetch, 5)
        } else if occupied == id {
            (floor, 0, plan.take, 2)
        } else if occupied == 0 {
            (floor, 0, plan.mount, 3)
        } else {
            return vec![];
        };
        // Leave an active support in place until the actor has used its crossing.
        if support == objects::parent(mem, actor)
            && support != floor
            && let Some(way) = self.access(mem, actor, floor, 0)
            && let Some(&first) = way.first()
            && self.exits.get(&support).is_some_and(|edges| {
                edges.iter().any(|edge| {
                    edge.direction == first
                        && edge.checks.iter().any(|(test, _)| {
                            self.transport.devices.get(test).is_some_and(|tools| {
                                tools
                                    .iter()
                                    .any(|&(tool, here, _)| tool == plan.support && here == support)
                            })
                        })
                })
            })
        {
            return (way.len() + remaining <= left)
                .then_some(who.commands[first])
                .into_iter()
                .collect();
        }
        let Some(path) = self.access(mem, actor, dest, cargo) else {
            return vec![];
        };
        (path.len() + remaining <= left)
            .then(|| who.commands[path.first().copied().unwrap_or(action)])
            .into_iter()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matching_actor_property_unlocks_pickup_and_support_retrieval() -> Result<()> {
        let ir = json!({
            "dispatch":{"actor":[30],"direct":[31],"action":[32],"stages":[{"sources":[{"phase":"direct","property":3}]}]},
            "dictionary":[{"address":1,"text":"stool","data":[128]},{"address":2,"text":"box","data":[128]}],
            "objects":[{"id":2,"properties":[{"id":8,"data":[0,1]}],"fields":[{"property":3,"candidate_routine":10}]},
                {"id":3,"properties":[{"id":8,"data":[0,2]}]}],
            "syntax":{"alternatives":[
                {"arity":1,"action":2,"slots":[{"preposition":4,"aliases":[{"text":"on"}]}],"aliases":[{"text":"stand"}]},
                {"arity":1,"action":3,"slots":[{}],"aliases":[{"text":"grab"}],"handler":{"address":11},"preaction":{"address":12}},
                {"arity":1,"action":4,"slots":[{"search_flags":["HELD","HAVE"]}],"aliases":[{"text":"put"}],"handler":{"address":13}}
            ]},
            "climb":[{"pc":1,"op":"get_prop","operands":[{"variable":30},{"small":5}]},
                {"pc":2,"op":"je","operands":[{"variable":32},{"small":2}]},
                {"pc":3,"op":"jin","operands":[{"small":2},{"variable":35}]},
                {"op":"store","operands":[{"small":36},{}],"origins":[[],[{"result":1}]],"guards":[{"pc":2,"when":true},{"pc":3,"when":true}]}],
            "take":[{"effects":[{"kind":"move","object":{"variable":31},"parent":{"variable":30}}]}],
            "check":[{"pc":4,"op":"jin","operands":[{"variable":31},{"small":4}]},
                {"pc":5,"op":"get_prop","operands":[{"variable":30},{"small":5}]},
                {"pc":6,"op":"je","operands":[{"variable":36},{}],"origins":[[],[{"result":5}]]},
                {"op":"rtrue","guards":[{"pc":4,"when":true},{"pc":6,"when":false}]}],
            "drop":[{"pc":7,"op":"get_parent","operands":[{"variable":30}]},
                {"op":"insert_obj","operands":[{"variable":31},{}],"origins":[[],[{"result":7}]]}]
        });
        let code = Code {
            ir: &ir,
            dispatcher: &ir["dispatch"],
            bodies: HashMap::from([
                (10, rows(&ir["climb"])),
                (11, rows(&ir["take"])),
                (12, rows(&ir["check"])),
                (13, rows(&ir["drop"])),
            ]),
        };
        let mut world = World::default();
        world.transport.room = Some(19);
        world.actors.insert(1, Actor::default());
        world.edge(5, 6, "east", None, None);
        let mut mem = [0u8; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[objects::child_address(&mem, 1) + 2] = 200;
        mem[201] = 5;
        mem[202] = 8;
        let place = |m: &mut [u8], id, holder| m[objects::child_address(m, id) - 2] = holder;
        place(&mut mem, 1, 5);
        place(&mut mem, 2, 5);
        place(&mut mem, 3, 4);
        place(&mut mem, 4, 6);
        world.elevated_items(&code, &mem, 6, &Syntax::new(&ir));
        let mut words = vec![];
        world.compile(&mut |line| {
            words.push(line);
            Ok(words.len() - 1)
        })?;
        let next = |m: &[u8], left| {
            world
                .elevation_offers(m, 1, 3, left)
                .first()
                .map(|&i| words[i].as_str())
        };
        assert_eq!(next(&mem, 6), Some("grab stool"));
        place(&mut mem, 2, 1);
        assert_eq!(next(&mem, 5), Some("east"));
        place(&mut mem, 1, 6);
        assert_eq!(next(&mem, 3), None);
        assert_eq!(next(&mem, 4), Some("put stool"));
        place(&mut mem, 2, 6);
        assert_eq!(next(&mem, 3), Some("stand on stool"));
        mem[57] = 9;
        assert_eq!(next(&mem, 2), None);
        mem[57] = 8;
        assert_eq!(next(&mem, 2), Some("grab box"));
        place(&mut mem, 3, 1);
        assert_eq!(next(&mem, 1), Some("grab stool"));
        place(&mut mem, 2, 1);
        assert_eq!(next(&mem, 1), None);
        Ok(())
    }
}

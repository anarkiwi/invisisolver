//! Actor-relative exits, mobile vehicles and tools that enable crossings.
use super::super::timer;
use super::*;

#[derive(Default)]
pub(super) struct Transport {
    pub(super) room: Option<u8>,
    pub(super) leave: BTreeMap<u16, usize>,
    pub(super) devices: BTreeMap<Leaf, BTreeSet<(u16, u16, usize)>>,
}

// The object whose direction property is read gives the current room.
fn room_variable(code: &Code, direct: u64) -> Option<u64> {
    let mut vars = BTreeSet::new();
    for reader in rows(&code.ir["exits"]["readers"]) {
        let body = code.bodies.get(&reader["routine"].as_u64()?)?;
        let op = body.iter().find(|i| i["pc"] == reader["at"])?;
        if op["op"] == "get_prop_addr"
            && op["operands"][1]["variable"] == direct
            && let Some(var @ 16..=255) = op["operands"][0]["variable"].as_u64()
        {
            vars.insert(var);
        }
    }
    (vars.len() == 1).then(|| *vars.first().unwrap())
}

impl World {
    pub(in crate::plan::ir) fn bind_transport(
        &mut self,
        code: &Code,
        vm: &Vm,
        syntax: &crate::parser::Syntax,
    ) {
        if self.actors.len() < 2 {
            return;
        }
        let (Some(actor), Some(direct)) = (
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) else {
            return;
        };
        let Some(room) = room_variable(code, direct) else {
            return;
        };
        // The status room belongs to the player and cannot localize another actor.
        if room == 16 {
            return;
        }
        self.transport.room = Some((room - 16) as u8);
        self.vehicles(code, vm, actor, direct, room);
        let tests: BTreeSet<_> = self
            .exits
            .values()
            .flatten()
            .flat_map(|e| &e.checks)
            .filter_map(|(t, _)| match t {
                Leaf::Global(s, goal::Compare::Eq, _)
                    if *s != 0 && Some(*s) != self.transport.room =>
                {
                    Some(t.clone())
                }
                _ => None,
            })
            .collect();
        if tests.is_empty() {
            return;
        }
        let mut tools = BTreeSet::new();
        for obj in rows(&code.ir["objects"]) {
            let Some(id @ 1..=255) = obj["id"].as_u64() else {
                continue;
            };
            if id > u64::from(vm.game.objects()) {
                continue;
            }
            let Some(body) = code.handler(id) else {
                continue;
            };
            for site in body {
                let Some(test) = rows(&site["effects"])
                    .iter()
                    .filter_map(timer::fact)
                    .find(|f| tests.contains(f))
                else {
                    continue;
                };
                let positive = guards(body, site).filter_map(|(g, when)| when.then_some(g));
                let Some(item) = positive.clone().find_map(|t| direct_binding(t, direct)) else {
                    continue;
                };
                if item == 0 || item > vm.game.objects() {
                    continue;
                }
                let places: BTreeSet<_> = positive
                    .filter(|t| t["op"] == "je" && t["operands"][0]["variable"] == room)
                    .flat_map(|t| rows(&t["operands"]).iter().skip(1))
                    .filter_map(literal)
                    .filter_map(|n| u16::try_from(n).ok())
                    .filter(|r| self.rooms.contains(r))
                    .collect();
                if places.is_empty() {
                    continue;
                }
                let (Some(tool), Some(target)) = (
                    syntax.distinct(item).or_else(|| noun(code, item)),
                    noun(code, id as u16),
                ) else {
                    continue;
                };
                let actions = code.actions(body, site);
                for row in rows(&code.ir["syntax"]["alternatives"]) {
                    let [first, second] = rows(&row["slots"]) else {
                        continue;
                    };
                    if !first["preposition"].is_null()
                        || !row["action"].as_u64().is_some_and(|a| actions.contains(&a))
                    {
                        continue;
                    }
                    let (Some(verb), Some(prep)) = (aliases(row).next(), aliases(second).next())
                    else {
                        continue;
                    };
                    let word = self.word(format!("{verb} {tool} {prep} {target}"));
                    tools.insert(item);
                    self.transport
                        .devices
                        .entry(test.clone())
                        .or_default()
                        .extend(places.iter().map(|&at| (item, at, word)));
                }
            }
        }
        tools.retain(|id| !self.take.keys().any(|(_, i)| i == id));
        if !tools.is_empty() {
            self.inventory(
                code,
                vm,
                &BTreeSet::new(),
                &tools,
                (actor, direct),
                Some(syntax),
            )
        }
    }

    fn vehicles(&mut self, code: &Code, vm: &Vm, actor: u64, direct: u64, room: u64) {
        for row in code.unary() {
            let (Some(body), Some(verb)) = (handler(code, row), aliases(row).next()) else {
                continue;
            };
            if moves(body, actor, direct).next().is_none() {
                continue;
            }
            for site in body {
                if site["op"] != "insert_obj" || site["operands"][1]["variable"] != room {
                    continue;
                }
                let Some(id @ 1..=255) = literal(&site["operands"][0]) else {
                    continue;
                };
                let id = id as u16;
                if id > vm.game.objects() {
                    continue;
                }
                let Some(name) = noun(code, id) else { continue };
                for path in rows(&site["origin_paths"]) {
                    let Some(to) = path["origins"][1]["constant"]
                        .as_u64()
                        .and_then(|n| u16::try_from(n).ok())
                    else {
                        continue;
                    };
                    let Some(from) = guards(body, path)
                        .find_map(|(g, w)| w.then(|| direct_binding(g, room)).flatten())
                    else {
                        continue;
                    };
                    if from == to || !self.rooms.contains(&from) || !self.rooms.contains(&to) {
                        continue;
                    }
                    let direction = self.word(format!("{verb} {name}"));
                    self.exits.entry(from).or_default().push(Edge {
                        to,
                        direction,
                        vehicle: Some(id),
                        ..Edge::default()
                    });
                    for leave in code.unary() {
                        if leave["slots"][0]["find"] == row["slots"][0]["find"]
                            && handler(code, leave)
                                .is_some_and(|b| moves(b, actor, room).next().is_some())
                            && let Some(exit) = aliases(leave).next()
                        {
                            let cmd = self.word(format!("{exit} {name}"));
                            self.transport.leave.insert(id, cmd);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn enable_crossing(
        &self,
        mem: &[u8],
        devices: &BTreeSet<(u16, u16, usize)>,
        left: usize,
    ) -> Vec<Vec<usize>> {
        let mut paths = BTreeSet::new();
        for &(item, at, word) in devices {
            let holder = objects::parent(mem, item);
            for (&who, a) in &self.actors {
                let (to, action, cargo) = if holder == who {
                    (at, word, item)
                } else if let Some(get) = self.pickup(mem, who, item) {
                    (holder, get, 0)
                } else {
                    continue;
                };
                let Some(mut path) = self.access(mem, who, to, cargo) else {
                    continue;
                };
                if path.len() >= left {
                    continue;
                }
                path.push(action);
                paths.insert((
                    path.len(),
                    path.into_iter().map(|i| a.commands[i]).collect::<Vec<_>>(),
                ));
            }
        }
        paths.into_iter().map(|(_, p)| p).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[ignore = "requires fixtures"]
    fn crossing_needs_the_tool_and_the_vehicle_at_the_departure_room() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let vm = goal::boot(&story, 1)?;
        let ir = json!({
            "dispatch":{"actor":[30],"direct":[31],"action":[32],"stages":[{"sources":[{"phase":"direct","property":3}]}]},
            "objects":[{"id":3,"properties":[{"id":18,"data":[0,1]}]},
                {"id":4,"properties":[{"id":18,"data":[0,2]}]},
                {"id":5,"properties":[{"id":18,"data":[0,3]}],"fields":[{"property":3,"candidate_routine":13}]}],
            "dictionary":[{"address":1,"text":"tram"},{"address":2,"text":"lever"},{"address":3,"text":"slot"}],
            "exits":{"readers":[{"routine":10,"at":90}]},
            "reader":[{"pc":90,"op":"get_prop_addr","operands":[{"variable":34},{"variable":31}]}],
            "syntax":{"alternatives":[
                {"arity":1,"slots":[{"find":8}],"aliases":[{"text":"enter"}],"handler":{"address":11}},
                {"arity":1,"slots":[{"find":8}],"aliases":[{"text":"leave"}],"handler":{"address":12}},
                {"arity":2,"action":6,"slots":[{},{"preposition":8,"aliases":[{"text":"in"}]}],"aliases":[{"text":"fit"}]}]},
            "board":[{"effects":[{"kind":"move","object":{"variable":30},"parent":{"variable":31}}]},
                {"pc":91,"op":"je","operands":[{"variable":34},{"small":7}]},
                {"op":"insert_obj","operands":[{"small":3},{"variable":34}],"origin_paths":[
                    {"guards":[{"pc":91,"when":true}],"origins":[{"constant":3},{"constant":8}]}]}],
            "leave":[{"effects":[{"kind":"move","object":{"variable":30},"parent":{"variable":34}}]}],
            "control":[{"pc":92,"op":"je","operands":[{"variable":32},{"small":6}]},
                {"pc":93,"op":"je","operands":[{"variable":31},{"small":4}]},
                {"pc":94,"op":"je","operands":[{"variable":34},{"small":6}]},
                {"guards":[{"pc":92,"when":true},{"pc":93,"when":true},{"pc":94,"when":true}],
                "effects":[{"kind":"variable","variable":{"small":35},"value":{"small":1}}]}]
        });
        let code = Code {
            ir: &ir,
            dispatcher: &ir["dispatch"],
            bodies: HashMap::from([
                (10, rows(&ir["reader"])),
                (11, rows(&ir["board"])),
                (12, rows(&ir["leave"])),
                (13, rows(&ir["control"])),
            ]),
        };
        let mut world = World::default();
        for id in [1, 2] {
            world.actors.insert(
                id,
                Actor {
                    prefix: format!("{id}, "),
                    ..Actor::default()
                },
            );
        }
        world.edge(6, 7, "up", None, None);
        world.edge(8, 9, "east", None, None);
        let enabled = Leaf::Global(19, goal::Compare::Eq, 1);
        world.exits.get_mut(&6).unwrap()[0].checks = vec![
            (Leaf::Global(18, goal::Compare::Eq, 6), None),
            (enabled.clone(), None),
        ];
        world.bind_transport(&code, &vm, &crate::parser::Syntax::new(&ir));
        let mut words = vec![];
        world.compile(&mut |line| {
            words.push(line);
            Ok(words.len() - 1)
        })?;
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        let place =
            |mem: &mut [u8], id: u16, parent| mem[objects::child_address(mem, id) - 2] = parent;
        place(&mut mem, 1, 6);
        place(&mut mem, 3, 7);
        place(&mut mem, 4, 1);
        let paths = |m: &[u8], f: &Leaf| {
            world
                .routes(m, f, 6)
                .into_iter()
                .flatten()
                .map(|i| words[i].as_str())
                .collect::<Vec<_>>()
        };
        let end = Leaf::Parent(1, 9);
        assert!(paths(&mem, &end).is_empty());
        assert_eq!(paths(&mem, &enabled), ["1, fit lever in slot"]);
        mem[16 + 19 * 2 + 1] = 1;
        assert_eq!(paths(&mem, &end), ["1, up", "1, enter tram", "1, east"]);
        place(&mut mem, 3, 8);
        assert!(paths(&mem, &end).is_empty());
        place(&mut mem, 1, 3);
        assert_eq!(paths(&mem, &end), ["1, leave tram", "1, east"]);
        Ok(())
    }
}

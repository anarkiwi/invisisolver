//! Actor entry into an object and room transitions dispatched by its handler.
use super::*;

pub(super) struct Boarding {
    enter: usize,
    pub(super) leave: Option<(u8, usize)>,
    hazards: BTreeSet<u16>,
    departures: BTreeMap<(u16, String), usize>,
}

fn callee<'a>(code: &Code<'a>, call: &Value) -> Option<&'a [Value]> {
    let [id] = rows(&call["call"]["targets"]) else {
        return None;
    };
    code.bodies.get(&id.as_u64()?).copied()
}

fn removes_vehicle(code: &Code, body: &[Value], test: &Value, vehicle: u16) -> bool {
    let mut next = if test["branch"]["when"] == true {
        &test["branch"]["to"]
    } else {
        &test["next"]
    };
    for _ in 0..body.len() {
        let Some(site) = body.iter().find(|s| next.is_number() && s["pc"] == *next) else {
            break;
        };
        if literal(&site["call"]["arguments"][0]) == Some(vehicle.into())
            && callee(code, site).is_some_and(|f| {
                f.iter()
                    .any(|r| r["op"] == "remove_obj" && r["operands"][0]["variable"] == 1)
            })
        {
            return true;
        }
        let [pc] = rows(&site["successors"]) else {
            break;
        };
        next = pc;
    }
    false
}

fn successor_lookup(body: &[Value]) -> bool {
    body.iter().any(|read| {
        read["op"] == "loadw"
            && read["operands"][0]["variable"] == 2
            && body.iter().any(|add| {
                add["op"] == "add"
                    && add["pc"] == read["origins"][1][0]["result"]
                    && literal(&add["operands"][1]) == Some(1)
                    && guards(body, add).any(|(g, yes)| {
                        yes && g["op"] == "je"
                            && g["operands"][1]["variable"] == 1
                            && body.iter().any(|key| {
                                key["op"] == "loadw"
                                    && key["pc"] == g["origins"][0][0]["result"]
                                    && key["operands"][0]["variable"] == 2
                                    && key["operands"][1] == add["operands"][0]
                            })
                    })
            })
    })
}

// A lookup keyed by the status room returns the argument of a room setter.
fn lookup(code: &Code, body: &[Value], table: u64) -> bool {
    body.iter().any(|read| {
        let args = rows(&read["call"]["arguments"]);
        args.len() == 2
            && args[0]["variable"] == 16
            && args[1]["variable"] == table
            && callee(code, read).is_some_and(successor_lookup)
            && body.iter().any(|call| {
                call["origins"][1][0]["result"] == read["pc"]
                    && callee(code, call).is_some_and(|f| {
                        f.iter().any(|s| {
                            s["op"] == "store"
                                && literal(&s["operands"][0]) == Some(16)
                                && s["operands"][1]["variable"] == 1
                        })
                    })
            })
    })
}

fn table(mem: &[u8], slot: u8) -> impl Iterator<Item = u16> + '_ {
    let start = goal::global(mem, slot) as u16 as usize;
    let bytes = mem
        .get(start..)
        .filter(|b| b.len() >= 2)
        .unwrap_or_default();
    let n = if bytes.is_empty() {
        0
    } else {
        usize::from(objects::word(bytes, 0))
    };
    bytes
        .get(2..2 + 2 * n)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| objects::word(p, 0))
}

impl World {
    pub(in crate::plan::ir) fn bind_boarding(
        &mut self,
        code: &Code,
        vm: &Vm,
        targets: &BTreeSet<(u16, u16)>,
    ) {
        let (Some(player), Some(actor), Some(direct)) = (
            self.primary(),
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) else {
            return;
        };
        for &(who, vehicle) in targets {
            if who != player || vehicle == 0 || self.rooms.contains(&vehicle) {
                continue;
            }
            let Some(body) = code.handler(vehicle.into()) else {
                continue;
            };
            let Some(name) = noun(code, vehicle) else {
                continue;
            };
            let Some(row) = code.unary().find(|r| {
                r["slots"][0]["find"].as_u64().is_some_and(|attr| {
                    attr < 32 && objects::flag(vm.memory(), vehicle, attr as u8)
                }) && handler(code, r).is_some_and(|b| moves(b, actor, direct).next().is_some())
            }) else {
                continue;
            };
            let (Some(verb), Some(action)) = (aliases(row).next(), row["action"].as_u64()) else {
                continue;
            };
            let leave = code.unary().find_map(|r| {
                if r["slots"][0]["find"] != row["slots"][0]["find"] {
                    return None;
                }
                let f = handler(code, r)?;
                let exit = moves(f, actor, 16).next()?;
                let bit = guards(f, exit).find_map(|(t, when)| {
                    if when
                        && t["op"] == "test_attr"
                        && t["operands"][0]["variable"] == 16
                        && let Some(n @ 0..32) = literal(&t["operands"][1])
                    {
                        Some(n as u8)
                    } else {
                        None
                    }
                })?;
                let verb = aliases(r).next()?;
                Some((bit, self.word(format!("{verb} {name}"))))
            });
            let mut b = Boarding {
                leave,
                enter: self.word(format!("{verb} {name}")),
                hazards: BTreeSet::new(),
                departures: BTreeMap::new(),
            };
            for site in body {
                let actions = code.actions(body, site);
                if actions.is_empty() {
                    continue;
                }
                if actions.contains(&action)
                    && site["op"] == "jin"
                    && site["operands"][1]["variable"] == actor
                    && let Some(item @ 1..=255) = literal(&site["operands"][0])
                    && item <= u64::from(vm.game.objects())
                    && removes_vehicle(code, body, site, vehicle)
                {
                    b.hazards.insert(item as u16);
                }
                let Some(var @ 16..=255) = site["call"]["arguments"][0]["variable"].as_u64() else {
                    continue;
                };
                if !callee(code, site).is_some_and(|f| lookup(code, f, 1)) {
                    continue;
                }
                let list = table(vm.memory(), (var - 16) as u8).collect::<Vec<_>>();
                for &[from, to] in list.as_chunks::<2>().0 {
                    if !self.rooms.contains(&from) || !self.rooms.contains(&to) {
                        continue;
                    }
                    let Some(room) =
                        super::super::object(code.ir, to.into()).and_then(|r| r["name"].as_str())
                    else {
                        continue;
                    };
                    for form in code
                        .unary()
                        .filter(|r| r["action"].as_u64().is_some_and(|a| actions.contains(&a)))
                    {
                        if let Some(verb) = aliases(form).next() {
                            let cmd = self.word(format!("{verb} {name}"));
                            b.departures.insert((from, room.to_owned()), cmd);
                        }
                    }
                }
            }
            self.boarding.insert(vehicle, b);
        }
        if self.boarding.is_empty() {
            return;
        }
        for q in rows(&code.ir["effect_paths"]["queues"]) {
            for r in rows(&q["registrations"]) {
                let Some(packed) = r["packed"].as_u64().and_then(|n| u16::try_from(n).ok()) else {
                    continue;
                };
                let Some(body) = code.bodies.get(&(u64::from(packed) * 2)) else {
                    continue;
                };
                for ins in *body {
                    let Some(var @ 16..=255) = ins["call"]["arguments"][1]["variable"].as_u64()
                    else {
                        continue;
                    };
                    if lookup(code, body, var) {
                        self.currents.insert(packed, (var - 16) as u8);
                    }
                }
            }
        }
    }

    pub(crate) fn boarding_goal(&self, fact: &Leaf) -> bool {
        matches!(*fact, Leaf::Parent(actor, vehicle)
            if self.primary() == Some(actor) && self.boarding.contains_key(&vehicle))
    }

    pub(crate) fn carried_toward(&self, mem: &[u8], callback: u16, fact: &Leaf) -> bool {
        let Some(&slot) = self.currents.get(&callback) else {
            return false;
        };
        let Leaf::Here(item) = *fact else {
            return false;
        };
        let Some(player) = self.primary() else {
            return false;
        };
        if !self.boarding.contains_key(&objects::parent(mem, player)) {
            return false;
        }
        let from = goal::global(mem, 0) as u16;
        let to = objects::parent(mem, item);
        table(mem, slot)
            .skip_while(|&room| room != from)
            .skip(1)
            .any(|room| room == to)
    }

    pub(super) fn embark(&self, mem: &[u8], who: u16, vehicle: u16) -> Option<Vec<usize>> {
        let b = self.boarding.get(&vehicle)?;
        if objects::parent(mem, who) == vehicle {
            return None;
        }
        let mut p = self.access(mem, who, objects::parent(mem, vehicle), 0)?;
        for &item in &b.hazards {
            if let Some(&drop) = self.release.get(&item)
                && self.droppable(mem, who, item)
            {
                p.push(drop)
            }
        }
        p.push(b.enter);
        Some(p)
    }

    pub(super) fn departure(&self, mem: &[u8], name: &str) -> Option<usize> {
        let player = self.primary()?;
        let vehicle = objects::parent(mem, player);
        let here = goal::global(mem, 0) as u16;
        let b = self.boarding.get(&vehicle)?;
        let &word = b.departures.get(&(here, name.to_owned()))?;
        Some(self.actors[&player].commands[word])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn successor_requires_a_matching_key_and_adjacent_word() {
        let mut body = json!([
            {"pc":1,"op":"loadw","operands":[{"variable":2},{"variable":4}]},
            {"pc":2,"op":"je","operands":[{"variable":0},{"variable":1}],"origins":[[{"result":1}]]},
            {"pc":3,"op":"add","operands":[{"variable":4},{"small":1}],"guards":[{"pc":2,"when":true}]},
            {"pc":4,"op":"loadw","operands":[{"variable":2},{"variable":0}],"origins":[[],[{"result":3}]]}
        ]);
        assert!(successor_lookup(rows(&body)));
        body[2]["operands"][1]["small"] = json!(2);
        assert!(!successor_lookup(rows(&body)));
        body[2]["operands"][1]["small"] = json!(1);
        body[2]["guards"][0]["when"] = json!(false);
        assert!(!successor_lookup(rows(&body)));
    }

    #[test]
    fn possession_must_lead_to_removal_of_the_same_vehicle() {
        let ir = json!({"remove":[{"op":"remove_obj","operands":[{"variable":1}]}],
            "handler":[{"branch":{"when":true,"to":4},"next":2},
                {"pc":2,"successors":[]},
                {"pc":4,"successors":[7]},
                {"pc":7,"call":{"targets":[8],"arguments":[{"small":3}]}}]});
        let code = Code {
            ir: &ir,
            dispatcher: &Value::Null,
            bodies: HashMap::from([(8, rows(&ir["remove"]))]),
        };
        let body = rows(&ir["handler"]);
        assert!(removes_vehicle(&code, body, &body[0], 3));
        assert!(!removes_vehicle(&code, body, &body[0], 4));
        assert!(!removes_vehicle(
            &code,
            body,
            &json!({"branch":{"when":false},"next":2}),
            3
        ));
    }

    #[test]
    fn boarding_and_drift_follow_live_parentage_and_direction() {
        let mut world = World::default();
        world.actors.insert(
            1,
            Actor {
                commands: vec![10, 11, 12],
                ..Actor::default()
            },
        );
        world.rooms.extend([6, 7, 8]);
        world.boarding.insert(
            2,
            Boarding {
                enter: 0,
                leave: None,
                hazards: BTreeSet::from([3]),
                departures: BTreeMap::from([((6, "bay".into()), 2)]),
            },
        );
        world.currents.insert(42, 1);
        world.release.insert(3, 1);
        world.take.insert(
            (1, 3),
            vec![Pickup {
                command: 1,
                tests: vec![],
            }],
        );
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[17] = 6;
        mem[19] = 32;
        mem[32..40].copy_from_slice(&[0, 3, 0, 6, 0, 7, 0, 8]);
        let place = |m: &mut [u8], id, p| m[objects::child_address(m, id) - 2] = p;
        place(&mut mem, 1, 6);
        place(&mut mem, 2, 6);
        place(&mut mem, 3, 1);
        place(&mut mem, 4, 8);
        let board = Leaf::Parent(1, 2);
        let goal = Leaf::Here(4);
        assert_eq!(world.routes(&mem, &board, 2), [vec![11, 10]]);
        assert!(!world.carried_toward(&mem, 42, &goal));
        place(&mut mem, 3, 6);
        assert_eq!(world.routes(&mem, &board, 1), [vec![10]]);
        place(&mut mem, 1, 2);
        assert_eq!(world.departure(&mem, "bay"), Some(12));
        assert!(!world.carried_toward(&mem, 41, &goal));
        assert!(world.carried_toward(&mem, 42, &goal));
        mem[17] = 7;
        place(&mut mem, 4, 6);
        assert!(!world.carried_toward(&mem, 42, &goal));
        assert_eq!(world.departure(&mem, "bay"), None);
        mem[19] = 255;
        assert_eq!(table(&mem, 1).next(), None);
    }
}

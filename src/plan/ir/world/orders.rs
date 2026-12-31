//! Addressed travel orders that store a destination in an actor-indexed record.
use super::super::{
    handlers,
    timer::{origin, slot},
};
use super::*;

#[derive(Default)]
pub(super) struct Orders {
    pub(super) routes: BTreeMap<u16, usize>,
    table: u8,
    property: u8,
    field: u16,
}

fn record(body: &[Value]) -> Option<(u8, u8, u16)> {
    body.iter().find_map(|s| {
        if s["op"] != "storew" || s["operands"][2]["variable"] != 2 {
            return None;
        }
        let read = origin(body, &s["origins"][0])?;
        let prop = origin(body, &read["origins"][1])?;
        if read["op"] != "loadw" || prop["op"] != "get_prop" || prop["operands"][0]["variable"] != 1
        {
            return None;
        }
        Some((
            slot(&read["operands"][0])?,
            literal(&prop["operands"][1])?.try_into().ok()?,
            literal(&s["operands"][1])?.try_into().ok()?,
        ))
    })
}

impl World {
    pub(in crate::plan::ir) fn bind_orders(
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
        for row in rows(&code.ir["syntax"]["alternatives"]) {
            if row["arity"] != 1 {
                continue;
            }
            let Some(body) = handler(code, row) else {
                continue;
            };
            for call in body {
                let [id] = rows(&call["call"]["targets"]) else {
                    continue;
                };
                let [a, b] = rows(&call["call"]["arguments"]) else {
                    continue;
                };
                if a["variable"] != actor || b["variable"] != direct {
                    continue;
                }
                let Some(parent) = guards(body, call).find_map(|(g, yes)| {
                    if yes && g["op"] == "jin" && g["operands"][0]["variable"] == direct {
                        literal(&g["operands"][1])
                    } else {
                        None
                    }
                }) else {
                    continue;
                };
                let Some((table, property, field)) = id
                    .as_u64()
                    .and_then(|p| code.bodies.get(&p))
                    .and_then(|b| record(b))
                else {
                    continue;
                };
                let mut routes = BTreeMap::new();
                for room in self.rooms.clone() {
                    if u64::from(objects::parent(vm.memory(), room)) == parent
                        && let Some(name) = syntax.distinct(room)
                        && let Some(text) = handlers::commands(row, &name, None).into_iter().next()
                    {
                        routes.insert(room, self.word(text));
                    }
                }
                self.orders = Orders {
                    routes,
                    table,
                    property,
                    field,
                };
                return;
            }
        }
    }

    pub(super) fn dispatch(&self, mem: &[u8], actor: u16, room: u16) -> Option<usize> {
        let orders = &self.orders;
        let word = *orders.routes.get(&room)?;
        let idx = usize::try_from(objects::property(mem, actor, orders.property)?).ok()?;
        let read = |pos: usize| {
            Some(usize::from(u16::from_be_bytes(
                mem.get(pos..pos + 2)?.try_into().ok()?,
            )))
        };
        let address = read(goal::global(mem, orders.table) as u16 as usize + idx * 2)?;
        if address == 0 || read(address + usize::from(orders.field) * 2)? == usize::from(room) {
            return None;
        }
        Some(self.actors.get(&actor)?.commands[word])
    }

    pub(super) fn concurrent(&self, mem: &[u8], goals: &BTreeSet<&Leaf>) -> Option<usize> {
        if self.orders.routes.is_empty() {
            return None;
        }
        let jobs = goals
            .iter()
            .filter_map(|&f| {
                let Leaf::Parent(actor, room) = *f else {
                    return None;
                };
                if !self.actors.contains_key(&actor) || !self.rooms.contains(&room) {
                    return None;
                }
                let path = self.access(mem, actor, room, 0)?;
                (!path.is_empty()).then_some((path.len(), actor, room))
            })
            .collect::<Vec<_>>();
        let &(len, who, dest) = jobs.iter().max()?;
        if len < 2 || !jobs.iter().any(|j| j.1 != who) {
            return None;
        }
        self.dispatch(mem, who, dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn destination_record_is_indexed_by_the_actors_property() {
        let mut body = json!([
            {"pc":1,"op":"get_prop","operands":[{"variable":1},{"small":6}]},
            {"pc":2,"op":"loadw","operands":[{"variable":22},{}],"origins":[[],[{"result":1}]]},
            {"pc":3,"op":"storew","operands":[{},{"small":4},{"variable":2}],"origins":[[{"result":2}]]}
        ]);
        assert_eq!(record(rows(&body)), Some((6, 6, 4)));
        body[0]["operands"][0]["variable"] = json!(2);
        assert_eq!(record(rows(&body)), None);
    }
}

//! Collective actions with individual setup and live participant checks.
use super::super::timer::{fact, origin, slot};
use super::*;

type Status = (u8, u8, i16);

fn status(body: &[Value], site: &Value) -> Option<Status> {
    let mut checks = BTreeMap::<_, BTreeSet<_>>::new();
    for (test, when) in guards(body, site) {
        if when || test["op"] != "jg" {
            continue;
        }
        let Some(table) = origin(body, &test["origins"][0]) else {
            continue;
        };
        let Some(property) = origin(body, &table["origins"][1]) else {
            continue;
        };
        let Some(member) = origin(body, &property["origins"][0]) else {
            continue;
        };
        if table["op"] == "loadw" && property["op"] == "get_prop" && member["op"] == "loadw" {
            let status = (
                slot(&table["operands"][0])?,
                literal(&property["operands"][1])?.try_into().ok()?,
                literal(&test["operands"][1])?.try_into().ok()?,
            );
            checks
                .entry((status, slot(&member["operands"][0])?))
                .or_default()
                .insert(literal(&member["operands"][1])?);
        }
    }
    checks
        .into_iter()
        .find_map(|((s, _), members)| (members.len() == 2).then_some(s))
}

struct Order {
    helper: u16,
    operator: u16,
    text: String,
    command: usize,
}

pub(super) struct Reveal {
    hidden: u8,
    status: Status,
    setup: Vec<(Gate, usize)>,
    orders: Vec<Order>,
}

impl Reveal {
    pub(super) fn operator(&self) -> Option<u16> {
        self.orders.first().map(|o| o.operator)
    }
    fn available(&self, mem: &[u8], who: u16) -> Option<()> {
        let (slot, property, limit) = self.status;
        let index = usize::try_from(objects::property(mem, who, property)?).ok()?;
        let addr = usize::from(goal::global(mem, slot) as u16) + index * 2;
        (index > 0 && i16::from_be_bytes(mem.get(addr..addr + 2)?.try_into().ok()?) <= limit)
            .then_some(())
    }
}

fn action(
    code: &Code,
    syntax: &crate::parser::Syntax,
    body: &[Value],
    site: &Value,
    target: u16,
) -> Option<String> {
    let name = syntax.distinct(target).or_else(|| noun(code, target))?;
    code.actions(body, site).into_iter().find_map(|action| {
        let row = code.unary().find(|row| row["action"] == action)?;
        Some(format!("{} {name}", aliases(row).next()?))
    })
}

fn writer(
    code: &Code,
    syntax: &crate::parser::Syntax,
    gate: Gate,
    actor: u64,
) -> Option<(u16, Option<u16>, String)> {
    let wanted = Leaf::Flag(gate.0, gate.1, gate.2);
    rows(&code.ir["objects"]).iter().find_map(|o| {
        let id = u16::try_from(o["id"].as_u64()?).ok()?;
        let body = code.handler(id.into())?;
        let site = body.iter().find(|s| {
            rows(&s["effects"])
                .iter()
                .filter_map(fact)
                .any(|f| f == wanted)
        })?;
        let who =
            guards(body, site).find_map(|(g, w)| w.then(|| direct_binding(g, actor)).flatten());
        Some((id, who, action(code, syntax, body, site, id)?))
    })
}

impl World {
    pub(in crate::plan::ir) fn bind_joint(
        &mut self,
        code: &Code,
        vm: &Vm,
        syntax: &crate::parser::Syntax,
    ) {
        let Some((id, marker, join)) = syntax.joint.as_ref() else {
            return;
        };
        let Some(prop) = rows(&code.dispatcher["stages"])
            .iter()
            .flat_map(|stage| rows(&stage["sources"]))
            .find(|source| source["phase"] == "actor")
            .and_then(|s| s["property"].as_u64())
        else {
            return;
        };
        let (Some(body), Some(actor), Some(direct)) = (
            code.property_handler((*id).into(), prop),
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) else {
            return;
        };
        for site in body {
            let Some(Leaf::Flag(item, hidden, false)) =
                rows(&site["effects"]).iter().filter_map(fact).next()
            else {
                continue;
            };
            if item == 0 || item > vm.game.objects() || hidden >= 32 {
                continue;
            }
            let positive = guards(body, site).filter_map(|(g, w)| w.then_some(g));
            let Some(target) = positive.clone().find_map(|g| direct_binding(g, direct)) else {
                continue;
            };
            let attrs = positive
                .filter_map(|g| {
                    (g["op"] == "test_attr").then_some(())?;
                    Some((
                        u16::try_from(literal(&g["operands"][0])?).ok()?,
                        u8::try_from(literal(&g["operands"][1])?).ok()?,
                    ))
                })
                .collect::<BTreeSet<_>>();
            if !attrs.contains(&(item, hidden)) {
                continue;
            }
            let Some((switch, bit)) = attrs
                .into_iter()
                .find(|&(obj, b)| obj != item && obj > 0 && obj <= vm.game.objects() && b < 32)
            else {
                continue;
            };
            let gate = (switch, bit, true);
            let (Some((receiver, operator, control)), Some(status), Some(verb)) = (
                writer(code, syntax, gate, actor),
                status(body, site),
                action(code, syntax, body, site, target),
            ) else {
                continue;
            };
            if receiver == 0 || receiver > vm.game.objects() {
                continue;
            }
            let mut setup = vec![];
            let reveal = (receiver, hidden, false);
            if !holds(vm.memory(), reveal)
                && let Some((_, _, inspect)) = writer(code, syntax, reveal, actor)
            {
                setup.push((reveal, self.word(inspect)));
            }
            setup.push((gate, self.word(control)));
            let mut orders = vec![];
            for (&who, a) in &self.actors {
                let Some(name) = a.prefix.strip_suffix(", ") else {
                    continue;
                };
                if operator.is_some_and(|op| op != who) {
                    continue;
                }
                for (&helper, b) in &self.actors {
                    let Some(other) = b.prefix.strip_suffix(", ") else {
                        continue;
                    };
                    if who == helper {
                        continue;
                    }
                    orders.push(Order {
                        helper,
                        operator: who,
                        text: format!("{marker} {other} {join} {name}, {verb}"),
                        command: 0,
                    });
                }
            }
            self.joint.insert(
                item,
                Reveal {
                    hidden,
                    status,
                    setup,
                    orders,
                },
            );
        }
    }

    pub(super) fn compile_joint(
        &mut self,
        intern: &mut impl FnMut(String) -> Result<usize>,
    ) -> Result<()> {
        for order in self.joint.values_mut().flat_map(|r| &mut r.orders) {
            order.command = intern(std::mem::take(&mut order.text))?;
        }
        Ok(())
    }

    pub(crate) fn joint_offers(&self, mem: &[u8], item: u16, left: usize) -> Vec<usize> {
        let Some(plan) = self.joint.get(&item) else {
            return vec![];
        };
        if !objects::flag(mem, item, plan.hidden) {
            return vec![];
        }
        let at = objects::parent(mem, item);
        let mut setup = plan.setup.iter().filter(|(gate, _)| !holds(mem, *gate));
        let required = setup.clone().count() + 1;
        let step = setup.next().map(|&(_, word)| word);
        let paths: BTreeMap<_, _> = self
            .actors
            .keys()
            .filter_map(|&who| {
                plan.available(mem, who)?;
                Some((who, self.access(mem, who, at, 0)?))
            })
            .collect();
        let options = plan
            .orders
            .iter()
            .filter_map(|order| {
                let operator = paths.get(&order.operator)?;
                let helper = paths.get(&order.helper)?;
                let cost = operator.len() + helper.len() + required;
                if cost > left {
                    return None;
                }
                let id = if let Some(word) = operator.first().copied().or(step) {
                    self.actors[&order.operator].commands[word]
                } else if let Some(&word) = helper.first() {
                    self.actors[&order.helper].commands[word]
                } else {
                    order.command
                };
                Some((cost, id))
            })
            .collect::<BTreeSet<_>>();
        let Some(&(best, _)) = options.first() else {
            return vec![];
        };
        options
            .into_iter()
            .take_while(|&(cost, _)| cost == best)
            .map(|(_, id)| id)
            .collect()
    }
}

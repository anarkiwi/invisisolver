//! Regress a terminal call through latched handler flags and location-dependent exchanges.
use super::super::{
    handlers,
    timer::{fact, origin, slot},
};
use super::*;
use crate::parser::Syntax;

struct Latch {
    flag: u8,
    selector: u8,
    action: u64,
    settings: BTreeMap<u8, u16>,
    placements: BTreeSet<(u16, u16)>,
}

fn latch(code: &Code, body: &[Value], flag: u8) -> Option<Latch> {
    let direct = role(code.dispatcher, "direct")?;
    let write = body.iter().find(|ins| {
        ins["op"] == "store"
            && literal(&ins["operands"][0]) == Some(u64::from(flag) + 16)
            && literal(&ins["operands"][1]).is_some_and(|v| v != 0)
    })?;
    let action = code.actions(body, write).into_iter().next()?;
    let mut settings = BTreeMap::new();
    let mut placements = BTreeSet::new();
    let mut selector = None;
    for (g, yes) in guards(body, write) {
        if !yes {
            continue;
        }
        let [arg, value] = rows(&g["operands"]) else {
            continue;
        };
        if g["op"] == "je" && arg["variable"] == direct {
            selector = slot(value);
        } else if g["op"] == "je"
            && arg["variable"] != role(code.dispatcher, "action")?
            && let (Some(id), Some(n)) = (slot(arg), literal(value))
        {
            settings.insert(id, n.try_into().ok()?);
        } else if g["op"] == "jin"
            && let (Some(item), Some(dest)) = (literal(arg), literal(value))
        {
            placements.insert((item.try_into().ok()?, dest.try_into().ok()?));
        }
    }
    Some(Latch {
        flag,
        selector: selector?,
        action,
        settings,
        placements,
    })
}

struct Trigger {
    pc: u64,
    latches: Vec<Latch>,
    targets: BTreeSet<Leaf>,
}

fn terminal(code: &Code, goals: &BTreeSet<Leaf>) -> Option<Trigger> {
    let mut targets = BTreeMap::new();
    for (&id, b) in &code.bodies {
        let writes = b
            .iter()
            .flat_map(|s| rows(&s["effects"]))
            .filter_map(fact)
            .filter(|f| matches!(f, Leaf::Global(..)) && goals.contains(f))
            .collect::<BTreeSet<_>>();
        if !writes.is_empty() {
            targets.insert(id, writes);
        }
    }
    let mut handlers: BTreeSet<_> = BTreeSet::new();
    for o in rows(&code.ir["objects"]) {
        if let Some(body) = o["id"].as_u64().and_then(|id| code.handler(id))
            && let Some(pc) = body.first().and_then(|i| i["pc"].as_u64())
            && handlers.insert(pc)
        {
            for site in body {
                let [addr] = rows(&site["call"]["targets"]) else {
                    continue;
                };
                let Some(effects) = addr.as_u64().and_then(|id| targets.get(&id)) else {
                    continue;
                };
                let flags = guards(body, site)
                    .filter(|(g, yes)| !*yes && g["op"] == "jz")
                    .filter_map(|(g, _)| slot(&g["operands"][0]))
                    .collect::<BTreeSet<_>>();
                let Some(latches) = flags
                    .iter()
                    .map(|&f| latch(code, body, f))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                if let Some(first) = latches.first()
                    && latches.len() > 1
                    && !first.settings.is_empty()
                    && latches.iter().all(|l| {
                        l.action == first.action
                            && l.settings == first.settings
                            && l.placements == first.placements
                    })
                {
                    return Some(Trigger {
                        pc,
                        latches,
                        targets: effects.clone(),
                    });
                }
            }
        }
    }
    None
}

struct Preparation {
    bit: u8,
    tool: u16,
    command: usize,
}

fn preparation(code: &Code, mem: &[u8], syntax: &Syntax, item: u16) -> Option<(u8, u16, String)> {
    let direct = role(code.dispatcher, "direct")?;
    let indirect = role(code.dispatcher, "indirect")?;
    let target = code.handler(item.into())?;
    let name = |n| syntax.distinct(n).or_else(|| noun(code, n));
    for r in rows(&code.ir["syntax"]["alternatives"]) {
        if r["arity"] != 2 {
            continue;
        }
        let Some(body) = handler(code, r) else {
            continue;
        };
        let Some(class @ 0..32) = r["slots"][0]["find"].as_u64() else {
            continue;
        };
        if !objects::flag(mem, item, class as u8) {
            continue;
        }
        for set in body {
            let Some(bit @ 0..32) = literal(&set["operands"][1]) else {
                continue;
            };
            if set["op"] != "set_attr"
                || set["operands"][0]["variable"] != direct
                || !target.iter().any(|g| {
                    g["op"] == "test_attr"
                        && literal(&g["operands"][0]) == Some(item.into())
                        && literal(&g["operands"][1]) == Some(bit)
                })
            {
                continue;
            }
            for g in body {
                if g["op"] != "je"
                    || g["operands"][0]["variable"] != indirect
                    || g["branch"]["when"] != true
                    || g["branch"]["to"] != set["pc"]
                {
                    continue;
                }
                let tool = u16::try_from(literal(&g["operands"][1])?).ok()?;
                if tool != 0 && tool <= objects::count(mem) {
                    let cmd = handlers::commands(r, &name(item)?, Some(&name(tool)?))
                        .into_iter()
                        .next()?;
                    return Some((bit as u8, tool, cmd));
                }
            }
        }
    }
    None
}

struct Exchange {
    prepare: Option<Preparation>,
    slot: u8,
    part: u16,
    room: u16,
    command: usize,
}

pub(super) struct Interlock {
    keys: BTreeMap<u16, usize>,
    discard: BTreeMap<u16, usize>,
    latches: Vec<Latch>,
    swaps: Vec<Exchange>,
    home: u16,
    targets: BTreeSet<Leaf>,
}

fn exchange(code: &Code, body: &[Value], variable: u8) -> Option<u16> {
    let direct = role(code.dispatcher, "direct")?;
    let indirect = role(code.dispatcher, "indirect")?;
    for site in body {
        if site["op"] != "store"
            || literal(&site["operands"][0]) != Some(16 + u64::from(variable))
            || site["operands"][1]["variable"] != indirect
        {
            continue;
        }
        for (g, yes) in guards(body, site) {
            if yes
                && g["op"] == "je"
                && let Some(parent) = origin(body, &g["origins"][0])
                && parent["op"] == "get_parent"
                && parent["operands"][0]["variable"] == direct
                && moves(body, indirect, parent["store"].as_u64()?)
                    .next()
                    .is_some()
            {
                return literal(&g["operands"][1])?.try_into().ok();
            }
        }
    }
    None
}

impl World {
    pub(in crate::plan::ir) fn bind_interlock(
        &mut self,
        code: &Code,
        vm: &Vm,
        syntax: &Syntax,
        goals: &BTreeSet<Leaf>,
    ) {
        if self.actors.len() < 2 {
            return;
        }
        let Some(Trigger {
            pc: handler_pc,
            latches,
            targets,
        }) = terminal(code, goals)
        else {
            return;
        };
        let mem = vm.memory();
        let valid = 1..=vm.game.objects();
        let name = |id| syntax.distinct(id).or_else(|| noun(code, id));
        let Some(verb) = code
            .unary()
            .find(|r| r["action"] == latches[0].action)
            .and_then(|r| aliases(r).next())
        else {
            return;
        };
        let mut keys = BTreeMap::new();
        let mut homes = BTreeSet::new();
        for id in valid.clone() {
            if code
                .handler(id.into())
                .and_then(|b| b.first())
                .is_some_and(|s| s["pc"] == handler_pc)
                && let Some(n) = name(id)
                && let Some((room, _)) = self.location(mem, id)
            {
                keys.insert(id, self.word(format!("{verb} {n}")));
                homes.insert(room);
            }
        }
        if keys.len() < latches.len() || homes.len() != 1 {
            return;
        }
        let mut swaps = vec![];
        for (&slot, &part) in &latches[0].settings {
            if !valid.contains(&part) {
                return;
            }
            let Some(n) = name(part) else { return };
            let installed = goal::global(mem, slot) as u16;
            if !valid.contains(&installed) {
                return;
            }
            let Some(old) = name(installed) else { return };
            let Some((room, _)) = self.location(mem, installed) else {
                return;
            };
            let Some(command) = rows(&code.ir["syntax"]["alternatives"])
                .iter()
                .find_map(|r| {
                    if r["arity"] != 2
                        || rows(&r["slots"][0]["search_flags"])
                            .iter()
                            .any(|flag| flag == "HAVE")
                        || exchange(code, handler(code, r)?, slot)?
                            != objects::parent(mem, installed)
                    {
                        return None;
                    }
                    handlers::commands(r, &old, Some(&n)).into_iter().next()
                })
            else {
                return;
            };
            let prepare =
                preparation(code, mem, syntax, part).map(|(bit, tool, line)| Preparation {
                    bit,
                    tool,
                    command: self.word(line),
                });
            swaps.push(Exchange {
                prepare,
                slot,
                part,
                room,
                command: self.word(command),
            });
        }
        if let (Some(actor), Some(direct)) = (
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) {
            let items = swaps.iter().map(|s| s.part).collect();
            self.inventory(
                code,
                vm,
                &latches[0].placements,
                &items,
                (actor, direct),
                Some(syntax),
            );
        }
        let mut discard = BTreeMap::new();
        if let (Some(actor), Some(direct)) = (
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) && let Some(drop) = release_verb(code, actor, direct)
        {
            let items = self.take.keys().map(|&(_, id)| id).collect::<BTreeSet<_>>();
            for id in items {
                let start = objects::parent(mem, id);
                if start != 0
                    && !self.rooms.contains(&start)
                    && !self.actors.contains_key(&start)
                    && !goals
                        .iter()
                        .any(|f| matches!(f,Leaf::Parent(item,_) if *item==id))
                    && !swaps
                        .iter()
                        .any(|s| s.part == id || s.prepare.as_ref().is_some_and(|p| p.tool == id))
                    && let Some(n) = name(id)
                {
                    discard.insert(id, self.word(format!("{drop} {n}")));
                }
            }
        }
        self.interlock = Some(Interlock {
            discard,
            keys,
            latches,
            swaps,
            home: homes.pop_first().unwrap(),
            targets,
        });
    }
}

impl World {
    fn approach_action(
        &self,
        mem: &[u8],
        left: usize,
        actor: u16,
        dest: u16,
        word: usize,
    ) -> Option<usize> {
        let walk = self.access(mem, actor, dest, 0)?;
        (walk.len() < left)
            .then(|| self.actors[&actor].commands[walk.first().copied().unwrap_or(word)])
    }

    fn prepare_part(
        &self,
        mem: &[u8],
        left: usize,
        expert: u16,
        part: u16,
        prep: &Preparation,
        discard: &BTreeMap<u16, usize>,
    ) -> Option<usize> {
        if objects::parent(mem, prep.tool) != expert
            && let Some(id) = discard.iter().find_map(|(&item, &word)| {
                (objects::parent(mem, item) == expert)
                    .then_some(self.actors[&expert].commands[word])
            })
        {
            return Some(id);
        }
        if let Some(&id) = self.elevation_offers(mem, expert, prep.tool, left).first() {
            return Some(id);
        }
        if objects::parent(mem, prep.tool) != expert {
            return None;
        }
        let target = objects::parent(mem, part);
        if self.location(mem, expert).map(|v| v.0) != Some(target) {
            if let Some(step) = self.approach_action(mem, left, expert, target, prep.command) {
                return Some(step);
            }
            return self
                .transport
                .devices
                .values()
                .filter(|set| {
                    set.iter()
                        .any(|&(item, _, _)| objects::parent(mem, item) == expert)
                })
                .flat_map(|d| self.enable_crossing(mem, d, left))
                .min_by_key(Vec::len)
                .and_then(|path| path.first().copied());
        }
        self.joint_offers(mem, part, left)
            .first()
            .copied()
            .or_else(|| self.approach_action(mem, left, expert, target, prep.command))
    }

    pub(crate) fn interlock_offer<'a>(
        &self,
        mem: &[u8],
        left: usize,
        ready: impl Iterator<Item = &'a Leaf>,
        path: &[usize],
    ) -> Option<usize> {
        if self.interlock.is_none() && self.orders.routes.is_empty() {
            return None;
        }
        let pending = ready.collect::<BTreeSet<_>>();
        if let Some(id) = self.concurrent(mem, &pending) {
            return Some(id);
        }
        let plan = self.interlock.as_ref()?;
        let terminal = plan.targets.iter().any(|g| pending.contains(g));
        if left == 0 {
            return None;
        }
        let room = |id| self.location(mem, id).map(|v| v.0);
        let execute = |actor, dest, word| self.approach_action(mem, left, actor, dest, word);
        let pickup = |who, item| {
            self.pickup(mem, who, item)
                .map(|w| self.actors[&who].commands[w])
        };
        // Reuse an actor that has handled the guarded container on this branch.
        let expert = self.actors.iter().find_map(|(&who, a)| {
            plan.latches[0]
                .placements
                .iter()
                .any(|p| {
                    self.insert
                        .get(p)
                        .is_some_and(|ids| ids.iter().any(|&w| path.contains(&a.commands[w])))
                })
                .then_some(who)
        });
        let mut missing = false;
        for s in &plan.swaps {
            if goal::global(mem, s.slot) as u16 == s.part {
                continue;
            }
            missing = true;
            let holder = objects::parent(mem, s.part);
            if self.actors.contains_key(&holder) && room(holder) == Some(s.room) {
                return execute(holder, s.room, s.command);
            }
            for &who in self.actors.keys() {
                // Use a planned trip to deliver the replacement before restoring the container.
                if pending.contains(&Leaf::Parent(who, s.room))
                    && who != holder
                    && room(who) == room(s.part)
                    && plan.latches[0]
                        .placements
                        .iter()
                        .any(|&(item, dest)| dest == holder && objects::parent(mem, item) != dest)
                {
                    return pickup(who, s.part);
                }
            }
            if terminal && self.joint.contains_key(&s.part) {
                let Some(prep) = &s.prepare else {
                    return self.joint_offers(mem, s.part, left).first().copied();
                };
                let expert = expert?;
                let operator = self.joint[&s.part].operator()?;
                if !objects::flag(mem, s.part, prep.bit) {
                    return self.prepare_part(mem, left, expert, s.part, prep, &plan.discard);
                }
                if room(expert) != Some(plan.home)
                    && let Some(id) = self.dispatch(mem, expert, plan.home)
                    && !path.contains(&id)
                {
                    return Some(id);
                }
                if holder == operator {
                    return execute(operator, s.room, s.command);
                }
                return pickup(operator, s.part);
            }
        }
        for &(item, dest) in &plan.latches[0].placements {
            let holder = objects::parent(mem, item);
            if holder == dest || !self.actors.contains_key(&holder) {
                continue;
            }
            if !terminal
                && !plan
                    .swaps
                    .iter()
                    .any(|s| self.actors.contains_key(&objects::parent(mem, s.part)))
            {
                continue;
            }
            if let Some(&word) = self
                .insert
                .get(&(item, dest))
                .and_then(|words| words.first())
                && path.last() == pickup(holder, item).as_ref()
            {
                return execute(holder, dest, word);
            }
            if let Some(who) = self
                .actors
                .keys()
                .copied()
                .filter(|&who| who != holder && room(who) == room(holder))
                .find(|&who| pickup(who, item).is_some_and(|id| path.contains(&id)))
            {
                return pickup(who, item);
            }
        }
        if missing || !terminal {
            return None;
        }
        let latch = plan
            .latches
            .iter()
            .find(|l| goal::global(mem, l.flag) == 0)?;
        let word = plan.keys.get(&(goal::global(mem, latch.selector) as u16))?;
        if let Some(who) = expert {
            return execute(who, plan.home, *word);
        }
        self.actors
            .keys()
            .filter_map(|&who| Some((self.access(mem, who, plan.home, 0)?.len(), who)))
            .min()
            .and_then(|(_, who)| execute(who, plan.home, *word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_common_guards_of_a_goal_writer_enable_terminal_actions() {
        let ir = json!({
            "dispatch":{"direct":[31],"action":[32],"stages":[{"sources":[{"phase":"direct","property":3}]}]},
            "objects":[{"id":5,"fields":[{"property":3,"candidate_routine":12}]}],
            "handler":[
                {"pc":1,"op":"je","operands":[{"variable":32},{"small":6}]},
                {"pc":2,"op":"je","operands":[{"variable":38},{"small":9}]},
                {"pc":3,"op":"jin","operands":[{"small":4},{"small":8}]},
                {"pc":4,"op":"je","operands":[{"variable":31},{"variable":40}]},
                {"pc":5,"op":"store","operands":[{"small":36},{"small":1}],
                    "guards":[{"pc":1,"when":true},{"pc":2,"when":true},{"pc":3,"when":true},{"pc":4,"when":true}]},
                {"pc":6,"op":"je","operands":[{"variable":31},{"variable":41}]},
                {"pc":7,"op":"store","operands":[{"small":37},{"small":1}],
                    "guards":[{"pc":1,"when":true},{"pc":2,"when":true},{"pc":3,"when":true},{"pc":6,"when":true}]},
                {"pc":8,"op":"jz","operands":[{"variable":36}]},
                {"pc":9,"op":"jz","operands":[{"variable":37}]},
                {"pc":10,"call":{"targets":[13]},"guards":[{"pc":8,"when":false},{"pc":9,"when":false}]}],
            "finish":[{"effects":[{"kind":"variable","variable":{"small":44},"value":{"small":7}}]}]
        });
        let goals = BTreeSet::from([Leaf::Global(28, goal::Compare::Eq, 7)]);
        let detect = |source: &Value, g: &BTreeSet<Leaf>| {
            let code = Code {
                ir: source,
                dispatcher: &source["dispatch"],
                bodies: HashMap::from([
                    (12, rows(&source["handler"])),
                    (13, rows(&source["finish"])),
                ]),
            };
            terminal(&code, g)
        };
        let trigger = detect(&ir, &goals).unwrap();
        assert_eq!(trigger.latches[0].settings, BTreeMap::from([(22, 9)]));
        assert_eq!(trigger.latches[1].placements, BTreeSet::from([(4, 8)]));
        assert_eq!(trigger.latches[1].selector, 25);
        assert!(detect(&ir, &BTreeSet::new()).is_none());
        let mut unrelated = ir;
        unrelated["handler"][6]["guards"][2]["when"] = json!(false);
        assert!(detect(&unrelated, &goals).is_none());
    }

    #[test]
    fn selector_and_completion_flags_are_read_from_the_current_prompt() {
        let end = Leaf::Global(12, goal::Compare::Eq, 1);
        let latch = |flag, selector| Latch {
            flag,
            selector,
            action: 1,
            settings: BTreeMap::new(),
            placements: BTreeSet::new(),
        };
        let mut world = World::default();
        world.actors.insert(
            1,
            Actor {
                commands: vec![13, 14],
                ..Actor::default()
            },
        );
        world.rooms.insert(7);
        world.interlock = Some(Interlock {
            keys: BTreeMap::from([(2, 0), (3, 1)]),
            discard: BTreeMap::new(),
            latches: vec![latch(1, 3), latch(2, 4)],
            swaps: vec![],
            home: 7,
            targets: BTreeSet::from([end.clone()]),
        });
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[objects::child_address(&mem, 1) - 2] = 7;
        let choose = |m: &[u8]| world.interlock_offer(m, 1, [&end].into_iter(), &[]);
        mem[23] = 3;
        mem[25] = 2;
        assert_eq!(choose(&mem), Some(14));
        mem[23] = 2;
        assert_eq!(choose(&mem), Some(13));
        mem[19] = 1;
        mem[25] = 3;
        assert_eq!(choose(&mem), Some(14));
        mem[21] = 1;
        assert_eq!(choose(&mem), None);
    }
}

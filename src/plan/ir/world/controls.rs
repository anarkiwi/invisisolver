//! Recover control actions for a cumulative cost updated by a turn callback.
use super::super::{
    handlers,
    timer::{origin, slot},
};
use super::*;

fn clock(test: &Value) -> Option<(u8, u8)> {
    (test["op"] == "jg").then_some(())?;
    Some((slot(&test["operands"][0])?, slot(&test["operands"][1])?))
}

type Cell = (u8, u16);

fn cell(load: &Value) -> Option<Cell> {
    (load["op"] == "loadw").then_some(())?;
    Some((
        slot(&load["operands"][0])?,
        literal(&load["operands"][1])?.try_into().ok()?,
    ))
}

enum Effect {
    Clear(u8),
    Set(Cell, u16, bool),
}

pub(super) struct Controls {
    target: (u8, i16),
    phase: (u8, u8),
    reserve: (u8, i16),
    actions: Vec<(u16, usize, Effect)>,
}

impl Controls {
    // A per-turn rate is reset, conditionally increased, then added to the total.
    fn counter(body: &[Value], goals: &BTreeSet<Leaf>) -> Option<(Self, u64)> {
        let (target, rate) = body.iter().find_map(|s| {
            let total = s["store"].as_u64()?;
            let rate = s["operands"][1]["variable"].as_u64()?;
            if s["op"] != "add"
                || s["operands"][0]["variable"] != total
                || rate < 16
                || !body.iter().any(|i| {
                    i["op"] == "store"
                        && literal(&i["operands"][0]) == Some(rate)
                        && literal(&i["operands"][1]) == Some(0)
                })
            {
                return None;
            }
            goals.iter().find_map(|g| match *g {
                Leaf::Global(k, goal::Compare::Eq, n) if u64::from(k) + 16 == total => {
                    Some(((k, n), rate))
                }
                _ => None,
            })
        })?;
        for i in body {
            if i["op"] != "inc" || literal(&i["operands"][0]) != Some(rate) {
                continue;
            }
            let tests = guards(body, i).filter_map(|(g, w)| w.then_some(g));
            let phase = tests.clone().find_map(clock);
            let reserve = tests.clone().find_map(|g| {
                (g["op"] == "jl").then_some(())?;
                Some((
                    slot(&g["operands"][0])?,
                    literal(&g["operands"][1])?.try_into().ok()?,
                ))
            });
            if let (Some(phase), Some(reserve)) = (phase, reserve) {
                return Some((
                    Self {
                        target,
                        phase,
                        reserve,
                        actions: vec![],
                    },
                    rate,
                ));
            }
        }
        None
    }

    // Invert a guarded table offset at an equality test on the adjusted result.
    fn offset(&self, body: &[Value], sub: &Value) -> Option<(Cell, u16)> {
        let load = origin(body, &sub["origins"][0])?;
        let var = sub["store"].as_u64()?;
        if !guards(body, sub).any(|(g, w)| w && clock(g) == Some(self.phase)) {
            return None;
        }
        let test = body.iter().find(|g| {
            g["op"] == "je"
                && g["operands"][0]["variable"] == var
                && rows(&g["origins"][0])
                    .iter()
                    .any(|o| o["result"] == sub["pc"])
        })?;
        let required = literal(&test["operands"][1])?.checked_add(literal(&sub["operands"][1])?)?;
        Some((cell(load)?, required.try_into().ok()?))
    }

    fn priority(&self, mem: &[u8], object: u16, effect: &Effect) -> Option<u8> {
        match *effect {
            Effect::Clear(bit) => objects::flag(mem, object, bit).then_some(1),
            Effect::Set((base, index), value, urgent) => {
                let at = usize::from(goal::global(mem, base) as u16) + usize::from(index) * 2;
                let current = u16::from_be_bytes(mem.get(at..at + 2)?.try_into().ok()?);
                if current == value {
                    return None;
                }
                if urgent {
                    return Some(0);
                }
                let (now, boundary) = self.phase;
                let (reserve, floor) = self.reserve;
                // Keep the reserve above its penalty threshold on both sides of the transition.
                (goal::global(mem, now) > goal::global(mem, boundary)
                    || goal::global(mem, reserve).saturating_sub(floor)
                        >= i16::try_from(value.abs_diff(current)).ok()?)
                .then_some(2)
            }
        }
    }
}

// The recurrent value follows a table setting and loses a positive amount each update.
fn drift(mem: &[u8], body: &[Value], sub: &Value) -> Option<Cell> {
    let call = origin(body, &sub["origins"][0])?;
    if sub["store"].as_u64().is_none_or(|n| n < 16)
        || call["op"] != "call"
        || call["operands"][1]["variable"] != sub["store"]
        || goal::global(mem, slot(&sub["operands"][1])?) <= 0
    {
        return None;
    }
    cell(origin(body, &call["origins"][2])?)
}

// Join the table index to its direct object's property and recover the numeric input bound.
fn setter(body: &[Value], write: &Value, direct: u64) -> Option<(u8, u8, u16)> {
    if write["op"] != "storew" {
        return None;
    }
    let index = origin(body, &write["origins"][1])?;
    if index["op"] != "get_prop" || index["operands"][0]["variable"] != direct {
        return None;
    }
    let value = slot(&write["operands"][2])?;
    let upper = guards(body, write).find_map(|(g, w)| {
        (!w && g["op"] == "jg" && slot(&g["operands"][0]) == Some(value)).then_some(())?;
        literal(&g["operands"][1])
    })?;
    Some((
        slot(&write["operands"][0])?,
        literal(&index["operands"][1])?.try_into().ok()?,
        upper.try_into().ok()?,
    ))
}

fn switches(code: &Code, tick: &[Value], rate: u64, phase: (u8, u8)) -> BTreeSet<(u16, u8)> {
    let mut bits = BTreeSet::new();
    for call in tick {
        let [target] = rows(&call["call"]["targets"]) else {
            continue;
        };
        let Some(body) = target.as_u64().and_then(|s| code.bodies.get(&s)) else {
            continue;
        };
        for operand in body
            .iter()
            .filter(|i| i["op"] == "inc" && literal(&i["operands"][0]) == Some(rate))
            .filter(|i| guards(body, i).any(|(g, w)| w && clock(g) == Some(phase)))
            .flat_map(|i| guards(body, i))
            .filter(|(g, w)| !w && g["op"] == "jz")
            .map(|(g, _)| &g["operands"][0])
        {
            for assign in body.iter().filter(|s| {
                s["op"] == "store" && literal(&s["operands"][0]) == operand["variable"].as_u64()
            }) {
                for branch in rows(&assign["origin_paths"]) {
                    if branch["origins"][1]["constant"] == 1 {
                        bits.extend(guards(body, branch).filter_map(|(g, w)| {
                            (w && g["op"] == "test_attr").then_some(())?;
                            Some((
                                literal(&g["operands"][0])?.try_into().ok()?,
                                literal(&g["operands"][1])?.try_into().ok()?,
                            ))
                        }));
                    }
                }
            }
        }
    }
    bits
}

impl World {
    pub(in crate::plan::ir) fn bind_controls(
        &mut self,
        code: &Code,
        mem: &[u8],
        syntax: &crate::parser::Syntax,
        goals: &BTreeSet<Leaf>,
    ) {
        let Some(direct) = role(code.dispatcher, "direct") else {
            return;
        };
        let callbacks: BTreeSet<_> = rows(&code.ir["effect_paths"]["queues"])
            .iter()
            .flat_map(|q| rows(&q["registrations"]))
            .filter_map(|r| r["packed"].as_u64()?.checked_mul(2))
            .collect();
        let bodies = callbacks
            .iter()
            .filter_map(|id| code.bodies.get(id).copied());
        let Some((mut plan, rate, tick)) = bodies
            .clone()
            .find_map(|b| Controls::counter(b, goals).map(|(p, r)| (p, r, b)))
        else {
            return;
        };
        let flags = switches(code, tick, rate, plan.phase);
        let mut cells = BTreeMap::new();
        for body in bodies {
            let reserve = body
                .iter()
                .any(|s| s["store"] == u64::from(plan.reserve.0) + 16);
            let measured = body.iter().any(|s| {
                s["store"].as_u64().is_some_and(|v| v >= 16)
                    && tick.iter().any(|i| {
                        matches!(i["op"].as_str(), Some("jg" | "jl"))
                            && i["operands"][0]["variable"] == s["store"]
                    })
            });
            for sub in body.iter().filter(|s| s["op"] == "sub") {
                if reserve && let Some((cell, value)) = plan.offset(body, sub) {
                    cells.insert(cell, Some(value));
                }
                if measured && let Some(cell) = drift(mem, body, sub) {
                    cells.insert(cell, None);
                }
            }
        }
        if flags.is_empty() && cells.is_empty() {
            return;
        }
        let mut bound = BTreeSet::new();
        let count = objects::count(mem);
        for row in rows(&code.ir["syntax"]["alternatives"]) {
            let Some(body) = handler(code, row) else {
                continue;
            };
            for s in body {
                let mut add = |object: u16, number: Option<u16>, effect| {
                    if object == 0 || object > count || bound.contains(&object) {
                        return;
                    }
                    let Some(name) = syntax
                        .distinct(object)
                        .or_else(|| handlers::phrase(code.ir, object.into()))
                    else {
                        return;
                    };
                    let number = number.map(|n| n.to_string());
                    if let Some(command) = handlers::commands(row, &name, number.as_deref())
                        .into_iter()
                        .next()
                    {
                        bound.insert(object);
                        plan.actions.push((object, self.word(command), effect));
                    }
                };
                if row["arity"] == 2
                    && let Some((base, prop, cap)) = setter(body, s, direct)
                {
                    for id in 1..=count {
                        if let Some(index @ 1..) = objects::property(mem, id, prop)
                            && let Some(&desired) = cells.get(&(base, index as u16))
                        {
                            let value = desired.unwrap_or(cap);
                            if value <= cap {
                                add(
                                    id,
                                    Some(value),
                                    Effect::Set((base, index as u16), value, desired.is_none()),
                                );
                            }
                        }
                    }
                } else if row["arity"] == 1
                    && s["op"] == "clear_attr"
                    && s["operands"][0]["variable"] == direct
                {
                    for &(id, bit) in &flags {
                        if bit < 32 && literal(&s["operands"][1]) == Some(bit.into()) {
                            add(id, None, Effect::Clear(bit));
                        }
                    }
                }
            }
        }
        self.controls = Some(plan);
    }

    pub(crate) fn regulate(&self, mem: &[u8], left: usize, last: Option<usize>) -> Option<usize> {
        let plan = self.controls.as_ref()?;
        if goal::global(mem, plan.target.0) > plan.target.1 {
            return None;
        }
        let mut best = None;
        for (object, word, effect) in &plan.actions {
            let Some(rank) = plan.priority(mem, *object, effect) else {
                continue;
            };
            for (&who, a) in &self.actors {
                let Some(path) = self.access(mem, who, objects::parent(mem, *object), 0) else {
                    continue;
                };
                if path.len() >= left || path.is_empty() && last == Some(a.commands[*word]) {
                    continue;
                }
                let option = (
                    rank,
                    path.len(),
                    who,
                    *object,
                    a.commands[path.first().copied().unwrap_or(*word)],
                );
                if best.is_none_or(|old| option < old) {
                    best = Some(option);
                }
            }
        }
        best.map(|p| p.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn controls_follow_live_table_switch_and_reserve() -> Result<()> {
        let ir = json!({
            "effect_paths":{"queues":[{"registrations":[{"packed":1},{"packed":2},{"packed":3}]}]},
            "dispatcher":{"direct":[30]},
            "dictionary":[{"address":1,"text":"pump","data":[128]},{"address":2,"text":"motor","data":[128]},
                {"address":3,"text":"damper","data":[128]}],
            "objects":[{"id":3,"properties":[{"id":5,"data":[0,1]}]},
                {"id":4,"properties":[{"id":5,"data":[0,2]}]},
                {"id":5,"properties":[{"id":5,"data":[0,3]}]}],
            "syntax":{"alternatives":[
                {"arity":1,"slots":[{}],"aliases":[{"text":"stop"}],"handler":{"address":10}},
                {"arity":2,"slots":[{},{"preposition":3,"aliases":[{"text":"at"}]}],
                    "aliases":[{"text":"adjust"}],"handler":{"address":12}}]},
            "tick":[{"op":"store","operands":[{"small":27},{"small":0}]},
                {"pc":10,"op":"jg","operands":[{"variable":20},{"variable":21}]},
                {"pc":11,"op":"jl","operands":[{"variable":22},{"small":15}]},
                {"op":"inc","operands":[{"small":27}],"guards":[{"pc":10,"when":true},{"pc":11,"when":true}]},
                {"call":{"targets":[8]}},{"op":"add","operands":[{"variable":26},{"variable":27}],"store":26}],
            "response":[{"pc":20,"op":"loadw","operands":[{"variable":25},{"small":1}]},
                {"pc":21,"op":"call","operands":[{},{"variable":22},{}],"origins":[[],[],[{"result":20}]]},
                {"op":"sub","operands":[{},{"variable":24}],"store":22,"origins":[[{"result":21}]]}],
            "reserve":[{"pc":30,"op":"jg","operands":[{"variable":20},{"variable":21}]},
                {"pc":31,"op":"loadw","operands":[{"variable":25},{"small":2}]},
                {"pc":32,"op":"sub","store":23,"operands":[{},{"small":7}],"origins":[[{"result":31}]],"guards":[{"pc":30,"when":true}]},
                {"pc":33,"op":"je","operands":[{"variable":23},{"small":5}],"origins":[[{"result":32}]]},
                {"op":"sub","store":22}],
            "cost":[{"pc":40,"op":"test_attr","operands":[{"small":4},{"small":1}]},
                {"op":"store","operands":[{"small":1},{}],"origin_paths":[{"origins":[{},{"constant":1}],"guards":[{"pc":40,"when":true}]}]},
                {"pc":41,"op":"jz","operands":[{"variable":1}]},
                {"pc":42,"op":"jg","operands":[{"variable":20},{"variable":21}]},
                {"op":"inc","operands":[{"small":27}],"guards":[{"pc":41,"when":false},{"pc":42,"when":true}]}],
            "stop":[{"op":"clear_attr","operands":[{"variable":30},{"small":1}]}],
            "adjust":[{"pc":50,"op":"get_prop","operands":[{"variable":30},{"small":4}]},
                {"pc":51,"op":"jg","operands":[{"variable":31},{"small":42}]},
                {"op":"storew","operands":[{"variable":25},{},{"variable":31}],"origins":[[],[{"result":50}]],"guards":[{"pc":51,"when":false}]}]
        });
        let code = Code {
            ir: &ir,
            dispatcher: &ir["dispatcher"],
            bodies: HashMap::from([
                (2, rows(&ir["tick"])),
                (4, rows(&ir["response"])),
                (6, rows(&ir["reserve"])),
                (8, rows(&ir["cost"])),
                (10, rows(&ir["stop"])),
                (12, rows(&ir["adjust"])),
            ]),
        };
        let mut mem = [0u8; 256];
        mem[0] = 3;
        mem[11] = 40;
        mem[13] = 16;
        let start = objects::flag_byte(&mem, 6, 0);
        for id in 1..=5 {
            let entry = objects::flag_byte(&mem, id, 0);
            mem[entry + 4] = u8::from(id != 1);
            let ptr = start + 4 * usize::from(id - 1);
            mem[entry + 8] = ptr as u8;
            if matches!(id, 3 | 5) {
                mem[ptr + 1] = 4;
                mem[ptr + 2] = if id == 3 { 1 } else { 2 };
            }
        }
        let flag = objects::flag_byte(&mem, 4, 1);
        mem[flag] = 64;
        mem[27] = 8;
        mem[29] = 20;
        mem[33] = 1;
        mem[35] = 192;
        mem[197] = 5;
        let mut world = World::default();
        world.rooms.insert(1);
        world.actors.insert(2, Actor::default());
        let syntax = crate::parser::Syntax::new(&ir);
        world.bind_controls(
            &code,
            &mem,
            &syntax,
            &BTreeSet::from([Leaf::Global(10, goal::Compare::Le, 2)]),
        );
        assert!(world.controls.is_none());
        world.bind_controls(
            &code,
            &mem,
            &syntax,
            &BTreeSet::from([Leaf::Global(10, goal::Compare::Eq, 2)]),
        );
        let mut words = vec![];
        world.compile(&mut |line| {
            words.push(line);
            Ok(words.len() - 1)
        })?;
        let next = |mem: &[u8]| world.regulate(mem, 1, None).map(|i| words[i].as_str());
        assert_eq!(next(&mem), Some("adjust pump at 42"));
        mem[195] = 42;
        assert_eq!(next(&mem), Some("stop motor"));
        mem[flag] = 0;
        assert_eq!(next(&mem), None);
        mem[25] = 9;
        assert_eq!(next(&mem), Some("adjust damper at 12"));
        mem[197] = 12;
        assert_eq!(next(&mem), None);
        Ok(())
    }
}

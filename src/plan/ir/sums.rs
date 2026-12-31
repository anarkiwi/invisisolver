//! Recognize a global plus a returned sum over a container's children.
use super::{literal, rows};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::HashMap;

fn producer<'a>(body: &'a [Value], site: &Value, i: usize, op: &str) -> Option<&'a Value> {
    let [source] = rows(&site["origins"][i]) else {
        return None;
    };
    let pc = source["result"].as_u64()?;
    body.iter().find(|s| s["pc"] == pc && s["op"] == op)
}

fn reduction(routine: &Value, call: &Value) -> Option<(u64, u64)> {
    let body = rows(&routine["instructions"]);
    let initial = |v: u64| {
        let i = v.checked_sub(1)? as usize;
        match rows(&call["call"]["arguments"]).get(i) {
            Some(arg) => literal(arg),
            None => routine["locals"][i].as_u64(),
        }
    };
    for add in body.iter().filter(|s| s["op"] == "add") {
        for i in 0..2 {
            let Some(read) = producer(body, add, i, "get_prop") else {
                continue;
            };
            let Some(acc @ 1..=15) = add["store"].as_u64() else {
                continue;
            };
            if add["operands"][1 - i]["variable"] != acc || initial(acc) != Some(0) {
                continue;
            }
            let recurrence = |origins: &Value| {
                let sources = rows(origins);
                sources.len() == 2
                    && sources.iter().any(|s| s["variable"] == acc)
                    && sources.iter().any(|s| s["result"] == add["pc"])
            };
            if !recurrence(&add["origins"][1 - i])
                || !body
                    .iter()
                    .any(|s| s["op"] == "ret" && recurrence(&s["return_origins"]))
            {
                continue;
            }
            let origins = rows(&read["origins"][0]);
            let source = |op: &str| {
                body.iter()
                    .find(|s| s["op"] == op && origins.iter().any(|o| o["result"] == s["pc"]))
            };
            let (Some(child), Some(sibling)) = (source("get_child"), source("get_sibling")) else {
                continue;
            };
            if origins.len() != 2
                || child["store"] != sibling["store"]
                || sibling["operands"][0]["variable"] != child["store"]
            {
                continue;
            }
            let [parent] = rows(&child["origins"][0]) else {
                continue;
            };
            let container = parent["constant"]
                .as_u64()
                .or_else(|| initial(parent["variable"].as_u64()?))?;
            return Some((container, literal(&read["operands"][1])?));
        }
    }
    None
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct Sum {
    pub(crate) slot: u8,
    pub(crate) base: u8,
    pub(crate) container: u16,
    pub(crate) property: u8,
    routine: u64,
    pc: u64,
    helper: u64,
}

pub(crate) fn derive(ir: &Value) -> Vec<Sum> {
    let routines: HashMap<_, _> = rows(&ir["routines"])
        .iter()
        .filter_map(|r| Some((r["id"].as_u64()?, r)))
        .collect();
    let mut out = vec![];
    for r in rows(&ir["routines"]) {
        let body = rows(&r["instructions"]);
        for add in body.iter().filter(|s| s["op"] == "add") {
            let Some(slot @ 16..=255) = add["store"].as_u64() else {
                continue;
            };
            for i in 0..2 {
                let Some(call) = producer(body, add, i, "call") else {
                    continue;
                };
                let [base] = rows(&add["origins"][1 - i]) else {
                    continue;
                };
                let Some(base @ 16..=255) = base["variable"].as_u64() else {
                    continue;
                };
                let [target] = rows(&call["call"]["targets"]) else {
                    continue;
                };
                if let Some(target) = target.as_u64()
                    && let Some(helper) = routines.get(&target)
                    && let Some((container, property)) = reduction(helper, call)
                    && let Ok(container @ 1..) = u16::try_from(container)
                    && let Ok(property @ 1..) = u8::try_from(property)
                    && let (Some(routine), Some(pc)) = (r["id"].as_u64(), add["pc"].as_u64())
                {
                    out.push(Sum {
                        routine,
                        pc,
                        helper: target,
                        slot: (slot - 16) as u8,
                        base: (base - 16) as u8,
                        container,
                        property,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sum_requires_loop_carried_property_and_return() {
        let mut ir = json!({"routines":[
            {"id":50,"instructions":[
                {"pc":51,"op":"call","call":{"targets":[60],"arguments":[]}},
                {"pc":52,"op":"add","origins":[[{"result":51}],[{"variable":20}]],"store":17}]},
            {"id":60,"locals":[9,0,0],"instructions":[
                {"pc":61,"op":"get_child","store":2,"origins":[[{"variable":1}]]},
                {"pc":62,"op":"get_prop","operands":[{},{"small":6}],"origins":[[{"result":61},{"result":64}]]},
                {"pc":63,"op":"add","store":3,"operands":[{"variable":3},{}],"origins":[[{"variable":3},{"result":63}],[{"result":62}]]},
                {"pc":64,"op":"get_sibling","store":2,"operands":[{"variable":2}]},
                {"pc":65,"op":"ret","return_origins":[{"variable":3},{"result":63}]}]}
        ]});
        assert_eq!(
            json!(derive(&ir)),
            json!([{"slot":1,"base":4,"container":9,"property":6,"routine":50,"pc":52,"helper":60}])
        );
        ir["routines"][0]["instructions"][0]["call"]["arguments"] = json!([{"small":7}]);
        assert_eq!(derive(&ir)[0].container, 7);
        ir["routines"][1]["instructions"][4]["return_origins"] = json!([{"variable":3}]);
        assert!(derive(&ir).is_empty());
    }
}

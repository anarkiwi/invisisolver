//! Lighting timers suspended by an explicit action and resumed by enabling the same entry.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn literal(v: &Value) -> Option<u16> {
    v["small"]
        .as_u64()
        .or_else(|| v["large"].as_u64())?
        .try_into()
        .ok()
}

fn light(body: &[Value], pc: u64, action: u64, douse: u16, lit_bit: u8) -> Option<u16> {
    let call = body.iter().find(|i| i["pc"] == pc)?;
    let guards = rows(&call["guards"]);
    let test = guards.iter().find(|g| {
        g["when"] == true
            && body.iter().any(|t| {
                t["pc"] == g["pc"]
                    && t["op"] == "je"
                    && t["operands"][0]["variable"] == action
                    && rows(&t["operands"])
                        .iter()
                        .skip(1)
                        .any(|a| literal(a) == Some(douse))
            })
    })?;
    let mut items = body.iter().filter_map(|site| {
        let conditions = rows(&site["guards"]);
        if site["op"] != "clear_attr"
            || literal(&site["operands"][1]) != Some(lit_bit.into())
            || !conditions.contains(test)
            || conditions.iter().any(|c| {
                guards
                    .iter()
                    .any(|g| c["pc"] == g["pc"] && c["when"] != g["when"])
            })
        {
            return None;
        }
        literal(&site["operands"][0]).filter(|&id| id != 0)
    });
    let first = items.next()?;
    items.all(|id| id == first).then_some(first)
}

pub(super) fn consumables(ir: &Value, lit_bit: u8, douse: u16) -> BTreeMap<u16, u16> {
    let d = &ir["dispatch"];
    let mut found = BTreeMap::<u16, BTreeSet<u16>>::new();
    let Some(dispatch) = rows(&d["candidates"])
        .iter()
        .find(|c| c["routine"].is_u64() && c["routine"] == d["perform"])
    else {
        return BTreeMap::new();
    };
    let [role] = rows(&dispatch["action"]) else {
        return BTreeMap::new();
    };
    let Some(action) = role.as_u64() else {
        return BTreeMap::new();
    };
    for queue in rows(&ir["effect_paths"]["queues"]) {
        let (Some(enabled), Some(delay)) = (
            queue["enabled"]["offset"].as_u64(),
            queue["delay"]["offset"].as_u64(),
        ) else {
            continue;
        };
        let mut timed = BTreeSet::new();
        let mut resumed = BTreeSet::new();
        let mut suspended = vec![];
        for r in rows(&queue["registrations"]) {
            let Some(packed @ 1..) = r["packed"].as_u64().and_then(|v| u16::try_from(v).ok())
            else {
                continue;
            };
            let writes = rows(&r["writes"]);
            let value = |offset| {
                writes
                    .iter()
                    .rev()
                    .find(|w| w["offset"] == offset)
                    .map(|w| &w["value"])
            };
            if value(delay).and_then(Value::as_u64).is_some_and(|v| v != 0) {
                timed.insert(packed);
            }
            match value(enabled).and_then(Value::as_u64) {
                Some(0) if value(delay).is_none() => suspended.push((packed, r)),
                Some(1..) if value(delay).is_none_or(|d| d.as_u64().is_some_and(|v| v != 0)) => {
                    resumed.insert(packed);
                }
                _ => {}
            }
        }
        for (packed, r) in suspended {
            if timed.contains(&packed)
                && resumed.contains(&packed)
                && let Some(pc) = r["pc"].as_u64()
                && let Some(handler) = rows(&ir["routines"])
                    .iter()
                    .find(|h| h["id"] == r["routine"])
                && let Some(id) = light(rows(&handler["instructions"]), pc, action, douse, lit_bit)
            {
                found.entry(id).or_default().insert(packed);
            }
        }
    }
    found
        .into_iter()
        .filter(|(_, set)| set.len() == 1)
        .map(|(id, set)| (id, *set.first().unwrap()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn associates_only_resumable_timers_on_the_douse_branch() {
        let ir = json!({
            "dispatch":{"perform":1,"candidates":[{"routine":1,"action":[55]}]},
            "effect_paths":{"queues":[{"enabled":{"offset":4},"delay":{"offset":2},
                "registrations":[
                    {"packed":70,"routine":6,"pc":11,"writes":[{"offset":4,"value":0}]},
                    {"packed":70,"routine":6,"pc":14,"writes":[{"offset":4,"value":1}]},
                    {"packed":70,"routine":2,"pc":7,"writes":[{"offset":2,"value":3}]}
                ]}]},
            "routines":[{"id":6,"instructions":[
                {"pc":10,"op":"je","operands":[{"variable":55},{"small":12},{"large":15}]},
                {"pc":11,"op":"call","guards":[{"pc":10,"when":true}]},
                {"pc":12,"op":"clear_attr","operands":[{"small":8},{"small":4}],
                    "guards":[{"pc":10,"when":true},{"pc":9,"when":true}]},
                {"pc":13,"op":"clear_attr","operands":[{"small":9},{"small":4}],
                    "guards":[{"pc":10,"when":false}]}
            ]}]
        });
        assert_eq!(consumables(&ir, 4, 15), BTreeMap::from([(8, 70)]));
        assert!(consumables(&ir, 4, 99).is_empty());
        assert!(consumables(&ir, 7, 15).is_empty());
        for (path, value) in [
            ("/effect_paths/queues/0/registrations/1/packed", json!(71)),
            (
                "/effect_paths/queues/0/registrations/2/writes/0/value",
                json!(0),
            ),
            (
                "/routines/0/instructions/2/operands/0",
                json!({"variable":8}),
            ),
            ("/routines/0/instructions/3/guards/0/when", json!(true)),
            ("/dispatch/candidates/0/action", json!([55, 56])),
        ] {
            let mut changed = ir.clone();
            *changed.pointer_mut(path).unwrap() = value;
            assert!(consumables(&changed, 4, 15).is_empty(), "{path}");
        }
    }
}

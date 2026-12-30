//! Candidate writes reachable from each packed queue callback.
use super::*;

pub(super) type Effects = HashMap<Leaf, std::collections::BTreeSet<(u16, Option<Leaf>)>>;

fn inventory(body: &[Value], site: &Value) -> Option<Leaf> {
    guards(body, site).find_map(|(test, when)| {
        if !when || test["op"] != "je" || rows(&test["operands"]).len() != 2 {
            return None;
        }
        let item = literal(&test["operands"][1])?;
        let parent = super::super::slice::owner(body, test)?;
        (item > 0 && parent > 0)
            .then_some(Leaf::Parent(item.try_into().ok()?, parent.try_into().ok()?))
    })
}

fn resolved(effect: &Value, site: &Value) -> Option<Leaf> {
    if let Some(leaf) = fact(effect) {
        return Some(leaf);
    }
    let keys: &[&str] = match effect["kind"].as_str()? {
        "attribute" => &["object", "attribute"],
        "variable" => &["variable", "value"],
        "move" => &["object", "parent"],
        "property" if !effect["value"].is_null() => &["object", "property", "value"],
        _ => return None,
    };
    let mut e = effect.clone();
    for (i, &key) in keys.iter().enumerate() {
        if literal(&e[key]).is_none() {
            e[key] = serde_json::json!({"large":site["operands"][i].as_u64()?});
        }
    }
    if e["kind"] == "property" {
        return Some(Leaf::Property(
            literal(&e["object"])?.try_into().ok()?,
            literal(&e["property"])?.try_into().ok()?,
            goal::Compare::Eq,
            u16::try_from(literal(&e["value"])?).ok()? as i16,
        ));
    }
    fact(&e)
}

// A lookup alone can identify a live callback, but cannot schedule a successor.
fn activates(queue: &Value, registration: &Value) -> bool {
    let enabled = &queue["enabled"]["offset"];
    let delay = &queue["delay"]["offset"];
    let mut active = false;
    for write in rows(&registration["writes"]) {
        if write["offset"] == *enabled || write["offset"] == *delay {
            if write["value"].as_u64().is_none_or(|v| v == 0) {
                return false;
            }
            active |= write["offset"] == *enabled;
        }
    }
    active
}

pub(super) fn producers(code: &Code, queue: &Value) -> Effects {
    let contexts = rows(&code.ir["effect_paths"]["contexts"]);
    let mut pending = vec![];
    let mut schedules = HashMap::new();
    let index = |v: &Value| usize::try_from(v.as_u64()?).ok();
    for r in rows(&queue["registrations"]) {
        let (Some(id), Some(packed)) = (index(&r["context"]), r["packed"].as_u64()) else {
            continue;
        };
        let Ok(packed @ 1..) = u16::try_from(packed) else {
            continue;
        };
        let Some(ctx) = contexts.get(id) else {
            continue;
        };
        if ctx["routine"] != u64::from(packed) * 2 || !rows(&ctx["arguments"]).is_empty() {
            continue;
        }
        pending.push((packed, id));
        if activates(queue, r)
            && let (Some(routine), Some(pc)) = (r["routine"].as_u64(), r["pc"].as_u64())
        {
            schedules.insert((routine, pc), id);
        }
    }
    let mut effects = Effects::new();
    let mut seen = HashSet::new();
    while let Some((packed, id)) = pending.pop() {
        let Some(context) = contexts.get(id) else {
            continue;
        };
        let Some(routine) = context["routine"].as_u64() else {
            continue;
        };
        if !seen.insert((packed, id))
            || code.dispatcher["routine"] == routine
            || queue["scanner"] == routine
        {
            continue;
        }
        let Some(body) = code.bodies.get(&routine) else {
            continue;
        };
        for site in rows(&context["sites"]) {
            let Some(pc) = site["pc"].as_u64() else {
                continue;
            };
            let Ok(i) =
                body.binary_search_by_key(&pc, |ins| ins["pc"].as_u64().unwrap_or_default())
            else {
                continue;
            };
            let ins = &body[i];
            for leaf in rows(&ins["effects"])
                .iter()
                .filter_map(|e| resolved(e, site))
            {
                effects
                    .entry(leaf)
                    .or_default()
                    .insert((packed, inventory(body, site)));
            }
            if ins["call"]["callback"] == true
                || site["redispatch"] == true
                || site["unresolved"] == true
            {
                continue;
            }
            if let Some(&child) = schedules.get(&(routine, pc)) {
                pending.push((packed, child));
            }
            pending.extend(
                rows(&site["callees"])
                    .iter()
                    .filter_map(index)
                    .map(|child| (packed, child)),
            );
        }
    }
    effects
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn graph() -> Value {
        json!({
            "queue":{"enabled":{"offset":2},"delay":{"offset":4},"registrations":[
                {"routine":50,"pc":51,"packed":50,"context":0,"writes":[]},
                {"routine":200,"pc":203,"packed":150,"context":2,"writes":[
                    {"routine":400,"pc":404,"offset":4,"value":5},
                    {"routine":200,"pc":209,"offset":2,"value":1}
                ]}
            ]},
            "effect_paths":{"contexts":[
                {"routine":100,"sites":[{"pc":101,"callees":[1]}]},
                {"routine":200,"arguments":[3],"sites":[
                    {"pc":201,"operands":[3,4]},{"pc":203,"callees":[4]},{"pc":209},{"pc":214,"callees":[0]}
                ]},
                {"routine":300,"sites":[{"pc":301,"operands":[21,65535]}]},
                {"routine":200,"arguments":[9],"sites":[{"pc":201,"operands":[9,4]}]},
                {"routine":400,"sites":[{"pc":404}]}
            ]},
            "routines":[
                {"id":100,"instructions":[{"pc":101,"call":{"targets":[200]}}]},
                {"id":200,"instructions":[
                    {"pc":201,"effects":[{"kind":"attribute","object":{"variable":1},"attribute":{"small":4},"value":true}]},
                    {"pc":203,"call":{"targets":[400]}},{"pc":209,"op":"storew"},{"pc":214,"call":{"targets":[100]}}
                ]},
                {"id":300,"instructions":[{"pc":301,"effects":[
                    {"kind":"variable","variable":{"small":21},"value":{"large":65535}}
                ]}]},
                {"id":400,"instructions":[{"pc":404,"op":"storew"}]}
            ]
        })
    }

    fn writers(ir: &Value) -> Effects {
        let code = Code {
            ir,
            dispatcher: &ir["dispatch"],
            bodies: rows(&ir["routines"])
                .iter()
                .map(|b| (b["id"].as_u64().unwrap(), rows(&b["instructions"])))
                .collect(),
        };
        producers(&code, &ir["queue"])
    }

    #[test]
    fn callbacks_inherit_helper_writes_and_enabled_successors() {
        let mut ir = graph();
        let flag = Leaf::Flag(3, 4, true);
        let global = Leaf::Global(5, goal::Compare::Eq, -1);
        let effects = writers(&ir);
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[&flag], [(50, None)].into());
        assert_eq!(effects[&global], [(50, None), (150, None)].into());
        for path in [
            "/queue/registrations/1/writes/0/value",
            "/queue/registrations/1/writes/1/value",
        ] {
            for v in [Value::Null, json!(0)] {
                let mut disabled = ir.clone();
                *disabled.pointer_mut(path).unwrap() = v;
                assert_eq!(writers(&disabled)[&global], [(150, None)].into());
            }
        }
        ir["queue"]["registrations"][1]["pc"] = json!(205);
        assert_eq!(writers(&ir)[&global], [(150, None)].into());
    }

    #[test]
    fn unbound_and_nonordinary_paths_are_excluded() {
        for (path, value) in [
            ("/queue/registrations/0/context", Value::Null),
            ("/queue/registrations/0/context", json!(3)),
            ("/queue/registrations/0/packed", json!(0)),
            ("/effect_paths/contexts/1/sites/0/operands/0", Value::Null),
            ("/effect_paths/contexts/0/sites/0/callees", json!([99])),
        ] {
            let mut ir = graph();
            *ir.pointer_mut(path).unwrap() = value;
            assert!(
                !writers(&ir).contains_key(&Leaf::Flag(3, 4, true)),
                "{path}"
            );
        }
        for key in ["redispatch", "unresolved"] {
            let mut ir = graph();
            ir["effect_paths"]["contexts"][0]["sites"][0][key] = json!(true);
            assert_eq!(writers(&ir).len(), 1);
        }
        let mut ir = graph();
        ir["routines"][0]["instructions"][0]["call"]["callback"] = json!(true);
        assert_eq!(writers(&ir).len(), 1);
    }
}

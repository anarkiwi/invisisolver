//! Recover command alternatives on incoming edges of a room-handler goal.
use super::grammar::Grammar;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn handler(ir: &Value, room: u16, pc: u64) -> Option<(&Value, &[Value])> {
    let d = &ir["dispatch"];
    let dispatch = rows(&d["candidates"])
        .iter()
        .find(|c| c["routine"].is_u64() && c["routine"] == d["perform"])?;
    let obj = rows(&ir["objects"]).iter().find(|o| o["id"] == room)?;
    let props = rows(&dispatch["stages"])
        .iter()
        .flat_map(|s| rows(&s["sources"]))
        .filter(|s| s["phase"] == "room")
        .filter_map(|s| s["property"].as_u64())
        .collect::<BTreeSet<_>>();
    let routines = rows(&obj["fields"])
        .iter()
        .filter(|f| f["property"].as_u64().is_some_and(|p| props.contains(&p)))
        .filter_map(|f| f["candidate_routine"].as_u64())
        .collect::<BTreeSet<_>>();
    if routines.is_empty() {
        return None;
    }
    rows(&ir["routines"])
        .iter()
        .filter(|r| r["id"].as_u64().is_some_and(|id| routines.contains(&id)))
        .map(|r| rows(&r["instructions"]))
        .find(|body| body.iter().any(|i| i["pc"] == pc))
        .map(|body| (dispatch, body))
}

fn values(tests: &[(&Value, bool)], slot: &Value) -> BTreeSet<u16> {
    let [role] = rows(slot) else {
        return BTreeSet::from([0]);
    };
    let mut allowed: Option<BTreeSet<u16>> = None;
    let mut excluded = BTreeSet::new();
    for &(ins, when) in tests {
        if ins["op"] != "je" || ins["operands"][0]["variable"] != *role {
            continue;
        }
        let Some(ids) = rows(&ins["operands"])
            .iter()
            .skip(1)
            .map(|v| u16::try_from(v["small"].as_u64().or_else(|| v["large"].as_u64())?).ok())
            .collect::<Option<BTreeSet<_>>>()
        else {
            continue;
        };
        if !when {
            excluded.extend(ids);
        } else if let Some(old) = &mut allowed {
            old.retain(|id| ids.contains(id));
        } else {
            allowed = Some(ids);
        }
    }
    let mut result = allowed.unwrap_or_else(|| BTreeSet::from([0]));
    result.retain(|id| !excluded.contains(id));
    result
}

fn bindings(dispatch: &Value, body: &[Value], pc: u64) -> BTreeSet<(u16, Vec<u16>)> {
    let mut incoming = BTreeMap::<_, Vec<_>>::new();
    let mut by_pc = BTreeMap::new();
    for ins in body {
        if let Some(at) = ins["pc"].as_u64() {
            by_pc.insert(at, ins);
        }
        for next in rows(&ins["successors"]).iter().filter_map(Value::as_u64) {
            incoming.entry(next).or_default().push(ins);
        }
    }
    let mut pending = vec![pc];
    let mut seen = BTreeSet::new();
    let mut result = BTreeSet::new();
    while let Some(at) = pending.pop() {
        if !seen.insert(at) {
            continue;
        }
        for &ins in incoming.get(&at).into_iter().flatten() {
            let Some(when) = ins["branch"]["when"].as_bool() else {
                if let Some(prev) = ins["pc"].as_u64() {
                    pending.push(prev);
                }
                continue;
            };
            if ins["branch"]["to"] == ins["next"] {
                continue;
            }
            let mut tests = rows(&ins["guards"])
                .iter()
                .filter_map(|g| Some((*by_pc.get(&g["pc"].as_u64()?)?, g["when"].as_bool()?)))
                .collect::<Vec<_>>();
            tests.push((ins, (ins["branch"]["to"] == at) == when));
            let direct = values(&tests, &dispatch["direct"]);
            let indirect = values(&tests, &dispatch["indirect"]);
            for action in values(&tests, &dispatch["action"]) {
                if action == 0 {
                    continue;
                }
                for &a in &direct {
                    for &b in &indirect {
                        let args = match (a, b) {
                            (0, 0) => vec![],
                            (0, _) => continue,
                            (_, 0) => vec![a],
                            _ => vec![a, b],
                        };
                        result.insert((action, args));
                    }
                }
            }
        }
    }
    result
}

pub(super) fn commands(ir: &Value, grammar: &Grammar, room: u16, pc: usize) -> Vec<String> {
    let readers = rows(&ir["exits"]["readers"]);
    let mut result = rows(&ir["exits"]["exits"])
        .iter()
        .filter(|e| e["object"] == room)
        .filter_map(|e| {
            handler(ir, u16::try_from(e["to"].as_u64()?).ok()?, pc as u64)?;
            grammar.direction(u16::try_from(e["direction"].as_u64()?).ok()?)
        })
        .collect::<Vec<_>>();
    for (action, args) in handler(ir, room, pc as u64)
        .into_iter()
        .flat_map(|(dispatch, body)| bindings(dispatch, body, pc as u64))
    {
        if let [number] = args.as_slice()
            && rows(&ir["syntax"]["alternatives"]).iter().any(|r| {
                r["action"] == action
                    && readers.iter().any(|reader| {
                        reader["routine"].is_u64() && reader["routine"] == r["handler"]["address"]
                    })
            })
            && let Some(word) = grammar.direction(*number)
        {
            result.push(word);
        } else {
            result.extend(grammar.commands(action, &args));
        }
    }
    result.sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    result.dedup();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model() -> Value {
        json!({
            "dispatch":{"perform":4,"candidates":[{"routine":4,"action":[20],"direct":[21],
                "stages":[{"sources":[{"phase":"room","property":7}]}]}]},
            "objects":[{"id":1,"fields":[{"property":7,"candidate_routine":50}]},
                {"id":2,"name":"gate","properties":[{"data":[0,1]}]}],
            "dictionary":[{"address":1,"text":"gate"}],
            "exits":{"readers":[{"routine":75}],"directions":[{"number":2,"words":["e"]}]},
            "syntax":{"alternatives":[
                {"action":5,"arity":0,"aliases":[{"text":"end"}],"slots":[]},
                {"action":6,"arity":1,"aliases":[{"text":"go"}],"slots":[{}],"handler":{"address":75}},
                {"action":7,"arity":1,"aliases":[{"text":"open"}],"slots":[{}],"handler":{"address":80}}
            ]},
            "routines":[{"id":50,"instructions":[
                {"pc":10,"op":"je","operands":[{"variable":20},{"small":5}],"next":11,
                 "branch":{"when":true,"to":16},"successors":[11,16]},
                {"pc":11,"op":"je","operands":[{"variable":20},{"small":6}],"next":12,
                 "branch":{"when":false,"to":13},"successors":[12,13]},
                {"pc":12,"op":"je","operands":[{"variable":21},{"small":2}],"next":13,
                 "branch":{"when":true,"to":16},"successors":[13,16],"guards":[{"pc":11,"when":true}]},
                {"pc":13,"op":"je","operands":[{"variable":20},{"large":7}],"next":14,
                 "branch":{"when":false,"to":"rfalse"},"successors":[14]},
                {"pc":14,"op":"je","operands":[{"variable":21},{"small":2}],"next":15,
                 "branch":{"when":false,"to":"rfalse"},"successors":[15],"guards":[{"pc":13,"when":true}]},
                {"pc":15,"op":"jump","successors":[16]},
                {"pc":16,"op":"print"}
            ]}]
        })
    }

    #[test]
    fn incoming_comparisons_remain_separate() {
        let mut ir = model();
        assert!(handler(&ir, 2, 16).is_none());
        assert!(handler(&ir, 1, 17).is_none());
        let (d, b) = handler(&ir, 1, 16).unwrap();
        assert_eq!(
            bindings(d, b, 16),
            BTreeSet::from([(5, vec![]), (6, vec![2]), (7, vec![2])])
        );
        ir["routines"][0]["instructions"][1]["operands"][1] = json!({"small":5});
        ir["routines"][0]["instructions"][2]["guards"] =
            json!([{"pc":11,"when":true},{"pc":10,"when":false}]);
        let (d, b) = handler(&ir, 1, 16).unwrap();
        assert_eq!(
            bindings(d, b, 16),
            BTreeSet::from([(5, vec![]), (7, vec![2])])
        );
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn movement_and_object_share_a_number() -> anyhow::Result<()> {
        let ir = model();
        let vm = crate::goal::boot(&std::fs::read("target/world.z3")?, 1)?;
        let grammar = Grammar::new(&ir, &vm);
        assert_eq!(commands(&ir, &grammar, 1, 16), ["e", "end", "open gate"]);
        assert!(commands(&ir, &grammar, 2, 16).is_empty());
        let mut ir = ir;
        ir["exits"]["exits"] = json!([{"object":2,"direction":2,"to":1}]);
        assert_eq!(commands(&ir, &grammar, 2, 16), ["e"]);
        Ok(())
    }
}

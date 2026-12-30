//! Single-word dispatch at a room's own line prompt.
use super::{Code, Rule, facts, globals, guards, literal, rows};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn branch(test: &Value, result: bool) -> Option<u64> {
    if test["branch"]["when"].as_bool()? == result {
        test["branch"]["to"].as_u64()
    } else {
        test["next"].as_u64()
    }
}

// Follow the nonmatching branch of each dictionary comparison. At a join the
// reaching definitions can include loads of later tokens on prefix paths.
fn dispatch(body: &[Value], read: &Value) -> BTreeMap<u64, Vec<u64>> {
    let mut choices = BTreeMap::new();
    let parse = &read["operands"][1];
    if parse.is_null() || literal(parse) == Some(0) {
        return choices;
    }
    let code: HashMap<_, _> = body
        .iter()
        .filter_map(|i| Some((i["pc"].as_u64()?, i)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut claimed = BTreeSet::new();
    let mut next = read["next"].as_u64();
    while let Some(pc) = next {
        let Some(&ins) = code.get(&pc) else { break };
        if !seen.insert(pc) {
            break;
        }
        let from = |op: &str| {
            rows(&ins["origins"][0]).iter().any(|origin| {
                origin["result"]
                    .as_u64()
                    .is_some_and(|at| seen.contains(&at) && code[&at]["op"] == op)
            })
        };
        next = match ins["op"].as_str() {
            Some("loadw" | "loadb")
                if ins["operands"][0] == *parse && literal(&ins["operands"][1]) == Some(1) =>
            {
                ins["next"].as_u64()
            }
            Some("jz") if from("loadb") || from("loadw") => branch(ins, false),
            Some("je") if from("loadw") => {
                let Some(addresses) = rows(&ins["operands"])
                    .iter()
                    .skip(1)
                    .map(literal)
                    .collect::<Option<Vec<_>>>()
                else {
                    break;
                };
                let words = addresses
                    .into_iter()
                    .filter(|a| claimed.insert(*a))
                    .collect();
                choices.insert(pc, words);
                branch(ins, false)
            }
            Some("jump") => ins["successors"][0].as_u64(),
            _ => break,
        };
    }
    choices
}

fn word(ir: &Value, address: u64) -> Option<&str> {
    let words = rows(&ir["dictionary"]);
    let i = words
        .binary_search_by_key(&address, |w| w["address"].as_u64().unwrap_or_default())
        .ok()?;
    words[i]["text"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
}

fn prompt(code: &Code, room: u64, body: &[Value], read: &Value, out: &mut Vec<Rule>) {
    let Some(pc) = read["pc"].as_u64() else {
        return;
    };
    let choices = dispatch(body, read);
    if choices.is_empty() {
        return;
    }
    let mut grouped = BTreeMap::<_, BTreeSet<_>>::new();
    for site in body {
        let effects: Vec<_> = rows(&site["effects"])
            .iter()
            .filter_map(|e| match e["kind"].as_str()? {
                "variable" => globals::store(e, code.dispatcher),
                "move" if literal(&e["parent"]) == Some(0) => None,
                _ => facts::effect(e),
            })
            .collect();
        if effects.is_empty() {
            continue;
        }
        let Some(words) = guards(body, site)
            .filter(|(_, when)| *when)
            .find_map(|(test, _)| choices.get(&test["pc"].as_u64()?))
        else {
            continue;
        };
        let mut requires = facts::requirements(code, body, site);
        requires.push(format!("global:0={room}"));
        requires.push(format!("prompt={pc:x}"));
        for command in words.iter().filter_map(|&a| word(code.ir, a)) {
            grouped
                .entry((command.to_owned(), requires.clone()))
                .or_default()
                .extend(effects.iter().cloned());
        }
    }
    out.extend(
        grouped
            .into_iter()
            .map(|((command, requires), effects)| Rule {
                command,
                requires,
                effects: effects.into_iter().collect(),
            }),
    );
}

pub(super) fn rules(code: &Code, out: &mut Vec<Rule>) {
    let props: BTreeSet<_> = rows(&code.dispatcher["stages"])
        .iter()
        .flat_map(|s| rows(&s["sources"]))
        .filter(|s| s["phase"] == "room")
        .filter_map(|s| s["property"].as_u64())
        .collect();
    for id in code.exit_rooms() {
        for body in props
            .iter()
            .filter_map(|&prop| code.property_handler(id, prop))
        {
            for read in body.iter().filter(|i| i["op"] == "sread") {
                prompt(code, id, body, read, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merged_token_origins_preserve_only_unprefixed_words() {
        let mut ir = json!({
            "dictionary":[{"address":81,"text":"say"},{"address":96,"text":"silence"}],
            "objects":[{"id":4,"fields":[{"property":3,"candidate_routine":40}]}],
            "exits":{"exits":[{"object":4}]},
            "dispatch":{"stages":[{"sources":[{"phase":"room","property":3}]}]},
            "body":[
                {"pc":9,"op":"jz","operands":[{"variable":24}]},
                {"pc":10,"op":"sread","operands":[{"variable":20},{"variable":21}],"next":11},
                {"pc":11,"op":"loadb","operands":[{"variable":21},{"small":1}],"next":12},
                {"pc":12,"op":"jz","origins":[[{"result":11}]],"branch":{"when":true,"to":10},"next":13},
                {"pc":13,"op":"loadw","operands":[{"variable":21},{"small":1}],"next":14},
                {"pc":14,"op":"je","operands":[{"variable":2},{"large":81}],"origins":[[{"result":13}]],
                    "branch":{"when":false,"to":16},"next":15},
                {"pc":15,"op":"loadw","operands":[{"variable":21},{"small":3}],"next":16},
                {"pc":16,"op":"je","operands":[{"variable":2},{"large":81},{"large":96}],
                    "origins":[[{"result":13},{"result":15}]],"branch":{"when":false,"to":10},"next":17},
                {"pc":17,"guards":[{"pc":9,"when":true},{"pc":16,"when":true}],
                    "effects":[{"kind":"variable","variable":{"small":24},"value":{"small":1}}]},
                {"pc":18,"guards":[{"pc":9,"when":true},{"pc":16,"when":true}],
                    "effects":[{"kind":"attribute","object":{"small":5},"attribute":{"small":7},"value":false}]}
            ]
        });
        let infer = |ir: &Value| {
            let mut out = vec![];
            rules(
                &Code {
                    ir,
                    dispatcher: &ir["dispatch"],
                    bodies: HashMap::from([(40, rows(&ir["body"]))]),
                },
                &mut out,
            );
            out
        };
        let out = infer(&ir);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].command, "silence");
        assert_eq!(out[0].requires, ["global:8=0", "global:0=4", "prompt=a"]);
        assert_eq!(out[0].effects, ["clear=#5,7", "global:8=1"]);
        ir["body"][7]["origins"][0] = json!([{"result":15}]);
        assert!(infer(&ir).is_empty());
        ir["body"][7]["origins"][0] = json!([{"result":13}]);
        ir["body"][4]["operands"][0] = json!({"variable":22});
        assert!(infer(&ir).is_empty());
    }
}

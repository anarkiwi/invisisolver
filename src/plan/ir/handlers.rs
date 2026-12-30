//! Literal global effects reached through the dispatcher's direct-object property.
use super::{
    Code, Rule, Vm, aliases, facts, globals, goal, guards, literal, nouns, object, objects, role,
    rows,
};
use anyhow::Result;
use serde_json::Value;
use std::collections::BTreeSet;

// Keep dictionary modifiers from the short name to distinguish sibling objects.
pub(super) fn phrase(ir: &Value, id: u64) -> Option<String> {
    let noun = nouns(ir, id).into_iter().next()?;
    let name = object(ir, id)?["name"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    let mut words = vec![];
    for word in name.split_whitespace() {
        if word.starts_with(&noun) {
            words.push(noun.as_str());
            return Some(words.join(" "));
        }
        if rows(&ir["dictionary"])
            .iter()
            .any(|w| w["text"] == word && w["data"][0].as_u64().is_none_or(|flags| flags & 32 != 0))
        {
            words.push(word);
        }
    }
    Some(noun)
}

fn accepts(body: &[Value], site: &Value, var: u64, id: u64) -> bool {
    guards(body, site).all(|(test, when)| {
        if test["operands"][0]["variable"] != var {
            return true;
        }
        match test["op"].as_str() {
            Some("jz") => (id == 0) == when,
            Some("je") => {
                let values = &rows(&test["operands"])[1..];
                values.iter().all(|v| literal(v).is_some())
                    && values.iter().any(|v| literal(v) == Some(id)) == when
            }
            _ => true,
        }
    })
}

// Binary phrases require a positive binding for the second slot. Zero denotes
// an absent indirect object and is subject to the same negative guards.
fn tools(body: &[Value], site: &Value, indirect: Option<u64>) -> BTreeSet<u64> {
    let Some(var) = indirect else {
        return BTreeSet::from([0]);
    };
    let mut ids = BTreeSet::from([0]);
    for (test, when) in guards(body, site) {
        if when && test["op"] == "je" && test["operands"][0]["variable"] == var {
            ids.extend(rows(&test["operands"]).iter().skip(1).filter_map(literal));
        }
    }
    ids.retain(|&id| accepts(body, site, var, id));
    ids
}

pub(super) fn commands(row: &Value, noun: &str, tool: Option<&str>) -> Vec<String> {
    let mut result = aliases(row).map(String::from).collect::<Vec<_>>();
    for (slot, word) in rows(&row["slots"]).iter().zip([Some(noun), tool]) {
        let Some(word) = word else { return vec![] };
        if slot["preposition"].is_null() {
            for s in &mut result {
                s.push(' ');
                s.push_str(word);
            }
        } else {
            result = result
                .iter()
                .flat_map(|s| aliases(slot).map(move |p| format!("{s} {p} {word}")))
                .collect();
        }
    }
    result
}

pub(super) fn rules(code: &Code, vm: &Vm, out: &mut Vec<Rule>) -> Result<()> {
    let start = out.len();
    let Some(direct) = role(code.dispatcher, "direct") else {
        return Ok(());
    };
    let indirect = role(code.dispatcher, "indirect");
    let actor_var = role(code.dispatcher, "actor");
    let mem = vm.memory();
    let actor = actor_var
        .map(|v| goal::global(mem, (v - 16) as u8) as u16)
        .unwrap_or_default();
    let rooms: BTreeSet<_> = rows(&code.ir["exits"]["exits"])
        .iter()
        .flat_map(|e| [&e["object"], &e["to"]])
        .filter_map(Value::as_u64)
        .collect();
    for obj in rows(&code.ir["objects"]) {
        let Some(id) = obj["id"]
            .as_u64()
            .filter(|n| (1..=u64::from(vm.game.objects())).contains(n))
        else {
            continue;
        };
        let Some(body) = code.handler(id) else {
            continue;
        };
        let parent = objects::parent(mem, id as u16);
        let scope = if parent == 0 {
            continue;
        } else if parent == actor {
            format!("in=#{id}:#{actor}")
        } else if rooms.contains(&u64::from(parent)) || goal::global(mem, 0) as u16 == parent {
            format!("global:0={parent}")
        } else {
            continue;
        };
        for site in body {
            let effects: Vec<_> = rows(&site["effects"])
                .iter()
                .filter_map(|e| globals::store(e, code.dispatcher))
                .collect();
            if effects.is_empty()
                || !accepts(body, site, direct, id)
                || actor_var.is_some_and(|v| !accepts(body, site, v, actor.into()))
            {
                continue;
            }
            let actions = code.actions(body, site);
            if actions.is_empty() {
                continue;
            }
            let Some(noun) = phrase(code.ir, id) else {
                continue;
            };
            let mut base = facts::requirements(code, body, site);
            base.push(scope.clone());
            base.extend(code.direct_guards(body, site, direct, id));
            for tool in tools(body, site, indirect) {
                let mut requires = base.clone();
                let instrument = if tool == 0 {
                    None
                } else {
                    if !(1..=vm.game.objects()).contains(&actor)
                        || tool > u64::from(vm.game.objects())
                    {
                        continue;
                    }
                    let (Some(indirect), Some(name)) = (indirect, phrase(code.ir, tool)) else {
                        continue;
                    };
                    requires.push(format!("in=#{tool}:#{actor}"));
                    requires.extend(code.direct_guards(body, site, indirect, tool));
                    Some(name)
                };
                let arity = 1 + usize::from(instrument.is_some());
                let mut seen = BTreeSet::new();
                for row in rows(&code.ir["syntax"]["alternatives"]) {
                    if row["arity"] != arity
                        || rows(&row["slots"]).len() != arity
                        || !row["action"].as_u64().is_some_and(|a| actions.contains(&a))
                    {
                        continue;
                    }
                    for command in commands(row, &noun, instrument.as_deref()) {
                        if seen.insert(command.clone()) {
                            out.push(Rule {
                                command,
                                requires: requires.clone(),
                                effects: effects.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    out[start..].sort_by_key(|r| r.command.split_whitespace().count());
    Ok(())
}

// Propagate removal of a routine argument backwards to the dispatcher's direct slot.
fn removers(code: &Code) -> BTreeSet<(u64, u64)> {
    use std::collections::{HashMap, VecDeque};
    let mut callers = HashMap::<u64, Vec<_>>::new();
    let mut pending = VecDeque::new();
    for (&id, &body) in &code.bodies {
        for site in body {
            if site["op"] == "remove_obj"
                && let [source] = rows(&site["origins"][0])
                && let Some(var) = source["variable"].as_u64()
            {
                pending.push_back((id, var));
            }
            if let [target] = rows(&site["call"]["targets"])
                && let Some(t) = target.as_u64()
                && site["call"]["callback"] != true
            {
                callers.entry(t).or_default().push((id, site));
            }
        }
    }
    let mut visited = BTreeSet::new();
    while let Some((id, var)) = pending.pop_front() {
        if !visited.insert((id, var)) {
            continue;
        }
        if !(1..=15).contains(&var) {
            continue;
        }
        for &(caller, site) in callers.get(&id).into_iter().flatten() {
            if let [source] = rows(&site["origins"][var as usize])
                && let Some(v) = source["variable"].as_u64()
            {
                pending.push_back((caller, v));
            }
        }
    }
    visited
}

pub(super) fn removals(code: &Code, vm: &Vm, items: &BTreeSet<u16>, out: &mut Vec<Rule>) {
    if items.is_empty() {
        return;
    }
    let (Some(direct), Some(tool), Some(actor)) = (
        role(code.dispatcher, "direct"),
        role(code.dispatcher, "indirect"),
        role(code.dispatcher, "actor"),
    ) else {
        return;
    };
    let who = goal::global(vm.memory(), (actor - 16) as u8) as u16;
    if !(1..=vm.game.objects()).contains(&who) {
        return;
    }
    let helpers = removers(code);
    for row in rows(&code.ir["syntax"]["alternatives"])
        .iter()
        .filter(|r| r["arity"] == 2 || r["arity"] == 0)
    {
        let Some(body) = row["handler"]["address"]
            .as_u64()
            .and_then(|id| code.bodies.get(&id))
        else {
            continue;
        };
        for call in *body {
            let [target] = rows(&call["call"]["targets"]) else {
                continue;
            };
            let Some(id) = target.as_u64() else { continue };
            if row["arity"] == 0 {
                for (arg, value) in rows(&call["call"]["arguments"]).iter().enumerate() {
                    if helpers.contains(&(id, 1 + arg as u64))
                        && let Some(item) = literal(value).and_then(|v| u16::try_from(v).ok())
                        && items.contains(&item)
                    {
                        for word in aliases(row) {
                            out.push(Rule {
                                command: word.to_owned(),
                                requires: facts::requirements(code, body, call),
                                effects: vec![format!("out=#{item}")],
                            });
                        }
                    }
                }
                continue;
            }
            if !helpers.contains(&(id, direct)) {
                continue;
            }
            let tests = guards(body, call);
            if !tests.clone().any(|(g, w)| {
                w && g["op"] == "jin"
                    && g["operands"][0]["variable"] == tool
                    && g["operands"][1]["variable"] == actor
            }) {
                continue;
            }
            let class = |var| {
                tests.clone().find_map(|(g, w)| {
                    if w && g["op"] == "test_attr" && g["operands"][0]["variable"] == var {
                        literal(&g["operands"][1])
                            .filter(|&n| n < 32)
                            .map(|n| n as u8)
                    } else {
                        None
                    }
                })
            };
            let (Some(target_bit), Some(tool_bit)) = (class(direct), class(tool)) else {
                continue;
            };
            for &item in items {
                let mem = vm.memory();
                if !objects::flag(mem, item, target_bit) {
                    continue;
                }
                let Some(noun) = phrase(code.ir, item.into()) else {
                    continue;
                };
                for id in 1..=vm.game.objects() {
                    if item == id
                        || !objects::flag(mem, id, tool_bit)
                        || !accepts(body, call, tool, id.into())
                    {
                        continue;
                    }
                    let Some(name) = phrase(code.ir, id.into()) else {
                        continue;
                    };
                    if let Some(command) = commands(row, &noun, Some(&name)).into_iter().next() {
                        let mut requires = facts::requirements(code, body, call);
                        requires.extend([format!("here=#{item}"), format!("in=#{id}:#{who}")]);
                        out.push(Rule {
                            command,
                            requires,
                            effects: vec![format!("out=#{item}")],
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::begin;
    use serde_json::json;
    use std::{collections::HashMap, fs};

    #[test]
    fn only_parser_modifiers_qualify_the_object() {
        let ir = json!({
            "objects":[{"id":1,"name":"red air pump","properties":[{"data":[0,3]}]}],
            "dictionary":[{"address":1,"text":"red","data":[34,1,0]},
                {"address":2,"text":"air","data":[128,1,0]},
                {"address":3,"text":"pump","data":[128,1,0]}]
        });
        assert_eq!(phrase(&ir, 1).as_deref(), Some("red pump"));
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn shared_handler_binds_role_guards_and_syntax_slots() -> Result<()> {
        let story = fs::read("target/world.z3")?;
        let mut vm = goal::boot(&story, 1)?;
        begin(&mut vm, &[])?;
        let find = |name| objects::resolve(name, &vm);
        let (box_id, hatch, coin) = (find("box")?, find("hatch")?, find("coin")?);
        let (hall, player) = (find("Hall")?, find("player")?);
        let ir = json!({
            "objects":[
                {"id":box_id,"name":"red box","fields":[{"property":8,"candidate_routine":100}],"properties":[{"data":[0,1]}]},
                {"id":hatch,"name":"hatch","fields":[{"property":8,"candidate_routine":100}],"properties":[{"data":[0,2]}]},
                {"id":coin,"name":"coin","properties":[{"data":[0,3]}]}
            ],
            "exits":{"exits":[{"object":1,"to":hall}]},
            "dictionary":[{"address":1,"text":"box"},{"address":2,"text":"hatch"},{"address":3,"text":"coin"},{"address":4,"text":"red"}],
            "syntax":{"alternatives":[
                {"action":7,"arity":1,"slots":[{}],"aliases":[{"text":"tap"},{"text":"tap"}]},
                {"action":7,"arity":2,"slots":[{},{"preposition":9,"aliases":[{"text":"using"},{"text":"with"}]}],"aliases":[{"text":"touch"}]}
            ]},
            "body":[
                {"pc":1,"op":"je","operands":[{"variable":20},{"small":7}]},
                {"pc":2,"op":"je","operands":[{"variable":21},{"small":box_id}]},
                {"pc":3,"op":"je","operands":[{"variable":22},{"small":coin}]},
                {"pc":4,"op":"jz","operands":[{"variable":23}]},
                {"guards":[{"pc":1,"when":true},{"pc":2,"when":true}],
                 "effects":[{"kind":"variable","variable":{"small":23},"value":{"small":1}}]},
                {"guards":[{"pc":1,"when":true},{"pc":2,"when":false},{"pc":3,"when":true},{"pc":4,"when":false}],
                 "effects":[{"kind":"variable","variable":{"small":24},"value":{"large":65535}}]}
            ]
        });
        let dispatcher = json!({"direct":[21],"indirect":[22],"actor":[19],"action":[20],
            "stages":[{"sources":[{"phase":"direct","property":8}]}]});
        let code = Code {
            ir: &ir,
            dispatcher: &dispatcher,
            bodies: HashMap::from([(100, rows(&ir["body"]))]),
        };
        let mut out = vec![];
        rules(&code, &vm, &mut out)?;
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].command, "tap red box");
        assert_eq!(out[0].requires, [format!("global:0={hall}")]);
        assert_eq!(out[0].effects, ["global:7=1"]);
        assert_eq!(out[1].command, "touch hatch using coin");
        assert_eq!(out[2].command, "touch hatch with coin");
        assert_eq!(
            out[2].requires,
            [
                "global:7!=0".to_string(),
                format!("global:0={hall}"),
                format!("in=#{coin}:#{player}")
            ]
        );
        assert_eq!(out[2].effects, ["global:8=-1"]);
        Ok(())
    }
}

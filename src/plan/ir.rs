//! Ground a slice of the dezorkify ZIL sidecar against the original story.
mod globals;
mod safety;
mod timer;
pub(super) use safety::Safety;
pub(super) use timer::Timer;
#[cfg(test)]
mod tests;

use super::{Leaf, Model, Rule, Spec, Vm, roots};
use crate::{begin, goal, objects};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn literal(value: &Value) -> Option<u64> {
    value["small"].as_u64().or_else(|| value["large"].as_u64())
}

fn aliases(row: &Value) -> impl Iterator<Item = &str> {
    rows(&row["aliases"])
        .iter()
        .filter_map(|a| a["text"].as_str())
        .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
}

fn object(ir: &Value, id: u64) -> Option<&Value> {
    rows(&ir["objects"]).iter().find(|o| o["id"] == id)
}

// A noun vector consists entirely of dictionary addresses. Prefer the short
// name's matching word, accounting for dictionary truncation.
fn nouns(ir: &Value, id: u64) -> Vec<String> {
    let Some(obj) = object(ir, id) else {
        return vec![];
    };
    let name = obj["name"].as_str().unwrap_or_default().to_lowercase();
    let dictionary = rows(&ir["dictionary"]);
    let mut words = vec![];
    for p in rows(&obj["properties"]) {
        let (pairs, tail) = rows(&p["data"]).as_chunks::<2>();
        if !tail.is_empty() {
            continue;
        }
        let group: Option<Vec<_>> = pairs
            .iter()
            .map(|pair| {
                let address = u16::from_be_bytes([
                    pair[0].as_u64()?.try_into().ok()?,
                    pair[1].as_u64()?.try_into().ok()?,
                ]);
                let i = dictionary
                    .binary_search_by_key(&u64::from(address), |w| {
                        w["address"].as_u64().unwrap_or_default()
                    })
                    .ok()?;
                let word = dictionary[i]["text"].as_str()?;
                (!word.is_empty() && !word.contains(char::is_whitespace)).then(|| word.to_owned())
            })
            .collect();
        if let Some(group) = group {
            words.extend(group);
        }
    }
    words.sort_by_key(|w| !name.split_whitespace().any(|part| part.starts_with(w)));
    words
}

fn flag(object: u64, bit: u64, set: bool) -> String {
    format!("{}=#{object},{bit}", if set { "set" } else { "clear" })
}

fn role(d: &Value, key: &str) -> Option<u64> {
    let [var] = rows(&d[key]) else { return None };
    var.as_u64().filter(|n| (16..=255).contains(n))
}

struct Code<'a> {
    ir: &'a Value,
    dispatcher: &'a Value,
    bodies: HashMap<u64, &'a [Value]>,
}

fn guards<'a>(body: &'a [Value], site: &'a Value) -> impl Iterator<Item = (&'a Value, bool)> {
    rows(&site["guards"]).iter().filter_map(|g| {
        Some((
            body.iter().find(|i| i["pc"] == g["pc"])?,
            g["when"].as_bool()?,
        ))
    })
}

impl<'a> Code<'a> {
    fn unary(&self) -> impl Iterator<Item = &'a Value> {
        rows(&self.ir["syntax"]["alternatives"])
            .iter()
            .filter(|r| r["arity"] == 1 && r["slots"][0]["preposition"].is_null())
    }

    fn actions(&self, body: &[Value], site: &Value) -> BTreeSet<u64> {
        let Some(var) = role(self.dispatcher, "action") else {
            return BTreeSet::new();
        };
        let mut actions: Option<BTreeSet<u64>> = None;
        for (test, when) in guards(body, site) {
            if when
                && test["op"] == "je"
                && test["operands"][0]["variable"] == var
                && let Some(values) = rows(&test["operands"])
                    .iter()
                    .skip(1)
                    .map(literal)
                    .collect::<Option<BTreeSet<_>>>()
            {
                match &mut actions {
                    Some(prior) => prior.retain(|a| values.contains(a)),
                    None => actions = Some(values),
                }
            }
        }
        actions.unwrap_or_default()
    }

    fn handler(&self, id: u64) -> Option<&'a [Value]> {
        let prop = rows(&self.dispatcher["stages"])
            .iter()
            .flat_map(|s| rows(&s["sources"]))
            .find(|s| s["phase"] == "direct")?["property"]
            .as_u64()?;
        let address = rows(&object(self.ir, id)?["fields"])
            .iter()
            .find(|f| f["property"] == prop)?["candidate_routine"]
            .as_u64()?;
        self.bodies.get(&address).copied()
    }

    // Bind the object passed to a helper only where the input local reaches the write.
    fn door_actions(&self, id: u64, bit: u64, set: bool) -> BTreeSet<u64> {
        let mut result = BTreeSet::new();
        let Some(handler) = self.handler(id) else {
            return result;
        };
        for call in handler {
            let [target] = rows(&call["call"]["targets"]) else {
                continue;
            };
            let Some(body) = target.as_u64().and_then(|t| self.bodies.get(&t)) else {
                continue;
            };
            let outer = self.actions(handler, call);
            for site in *body {
                for effect in rows(&site["effects"]) {
                    if effect["kind"] != "attribute"
                        || literal(&effect["attribute"]) != Some(bit)
                        || effect["value"] != set
                    {
                        continue;
                    }
                    let Some(local @ 1..=15) = effect["object"]["variable"].as_u64() else {
                        continue;
                    };
                    if literal(&call["call"]["arguments"][local as usize - 1]) == Some(id)
                        && matches!(rows(&site["origins"][0]),[source] if source["variable"]==local)
                    {
                        let inner = self.actions(body, site);
                        result.extend(outer.intersection(&inner).copied());
                    }
                }
            }
        }
        result
    }

    fn direct_guards(&self, body: &[Value], site: &Value, direct: u64, id: u64) -> Vec<String> {
        guards(body, site)
            .filter_map(|(test, when)| {
                (test["op"] == "test_attr" && test["operands"][0]["variable"] == direct)
                    .then_some(())?;
                Some(flag(id, literal(&test["operands"][1])?, when))
            })
            .collect()
    }

    fn attribute(&self, id: u64, bit: u64, set: bool, scope: &str, output: &mut Vec<Rule>) {
        let Some(noun) = nouns(self.ir, id).into_iter().next() else {
            return;
        };
        let actions = self.door_actions(id, bit, set);
        let Some(direct) = role(self.dispatcher, "direct") else {
            return;
        };
        for row in self.unary() {
            let mut emit = |mut requires: Vec<String>| {
                requires.push(scope.to_owned());
                let before = flag(id, bit, !set);
                if !requires.contains(&before) {
                    requires.push(before)
                }
                for verb in aliases(row) {
                    output.push(Rule {
                        command: format!("{verb} {noun}"),
                        requires: requires.clone(),
                        effects: vec![flag(id, bit, set)],
                    });
                }
            };
            if row["action"].as_u64().is_some_and(|a| actions.contains(&a)) {
                emit(vec![]);
            }
            let Some(body) = row["handler"]["address"]
                .as_u64()
                .and_then(|a| self.bodies.get(&a))
            else {
                continue;
            };
            for site in *body {
                if rows(&site["effects"]).iter().any(|e| {
                    e["kind"] == "attribute"
                        && e["object"]["variable"] == direct
                        && literal(&e["attribute"]) == Some(bit)
                        && e["value"] == set
                }) {
                    emit(self.direct_guards(body, site, direct, id));
                }
            }
        }
    }

    fn exits(&self, output: &mut Vec<Rule>) {
        let exits = &self.ir["exits"];
        let mut doors = BTreeSet::new();
        for e in rows(&exits["exits"]) {
            let (Some(from), Some(to)) = (e["object"].as_u64(), e["to"].as_u64()) else {
                continue;
            };
            let Some(direction) = rows(&exits["directions"])
                .iter()
                .find(|d| d["number"] == e["direction"])
            else {
                continue;
            };
            let Some(word) = rows(&direction["words"])
                .iter()
                .filter_map(Value::as_str)
                .next()
            else {
                continue;
            };
            let scope = format!("global:0={from}");
            let mut requires = vec![scope.clone()];
            match e["kind"].as_str() {
                Some("to") => {}
                Some("attribute") => {
                    let a = &e["attribute"];
                    let (Some(id), Some(bit), Some(set)) = (
                        a["object"].as_u64(),
                        a["number"].as_u64(),
                        a["set"].as_bool(),
                    ) else {
                        continue;
                    };
                    requires.push(flag(id, bit, set));
                    doors.insert((id, bit, set, scope));
                }
                _ => continue,
            }
            let mut effects = vec![format!("global:0={to}")];
            if let Some(name) = object(self.ir, to)
                .and_then(|o| o["name"].as_str())
                .filter(|s| !s.is_empty())
            {
                effects.push(format!("room={name}"));
            }
            output.push(Rule {
                command: word.to_owned(),
                requires,
                effects,
            });
        }
        for (id, bit, set, scope) in doors {
            self.attribute(id, bit, set, &scope, output);
        }
    }
}

pub(super) fn load(text: &str, vm: &mut Vm, spec: &Spec) -> Result<Model> {
    let ir: Value = serde_json::from_str(text)?;
    if ir.get("schema").is_none() {
        return Ok(serde_json::from_value(ir)?);
    }
    ensure!(
        matches!(rows(&ir["schema"]), [major,minor] if *major==1 && minor.is_u64()),
        "unsupported ZIL IR schema"
    );
    let story_sha256 = vm.game.program.story().sha256();
    ensure!(
        ir["story"]["sha256"] == story_sha256 && ir["version"] == vm.game.version(),
        "IR is for another story"
    );
    ensure!(
        ir["routines"].is_array() && ir["objects"].is_array() && ir["dictionary"].is_array(),
        "incomplete ZIL IR"
    );
    let dispatch = &ir["dispatch"];
    let dispatcher = rows(&dispatch["candidates"])
        .iter()
        .find(|d| d["routine"].is_u64() && d["routine"] == dispatch["perform"])
        .context("missing unique dispatcher")?;
    let code = Code {
        ir: &ir,
        dispatcher,
        bodies: rows(&ir["routines"])
            .iter()
            .filter_map(|r| Some((r["id"].as_u64()?, rows(&r["instructions"]))))
            .collect(),
    };
    let mut rules = vec![];
    globals::rules(&ir, dispatcher, &mut rules);
    let mut timers = vec![];
    let mut protections = Safety::default();
    if vm.game.version() == 3 {
        timers = timer::discover(&code);
        code.exits(&mut rules);
        begin(vm, &[])?;
        protections = safety::derive(&code, vm, spec, &mut rules);
        for phase in spec.phases() {
            let mut facts = vec![];
            roots(&phase.test, &mut facts)?;
            for fact in facts {
                code.inventory(vm, fact, &mut rules);
            }
        }
    }
    eprintln!(
        "ZIL IR {} rules from {} routines, {} countdown scans",
        rules.len(),
        code.bodies.len(),
        timers.len()
    );
    Ok(Model {
        story_sha256,
        rules,
        timers,
        protections,
    })
}

// Find a rejection on a parent's attribute, conditional on the parent being a container.
fn parent_bit(body: &[Value], test: &Value, direct: u64) -> Option<u64> {
    if test["op"] != "test_attr" {
        return None;
    }
    let [origin] = rows(&test["origins"][0]) else {
        return None;
    };
    let pc = origin["result"].as_u64()?;
    let read = body.iter().find(|i| i["pc"] == pc)?;
    (read["op"] == "get_parent" && read["operands"][0]["variable"] == direct).then_some(())?;
    literal(&test["operands"][1])
}

fn container_gate(body: &[Value], direct: u64) -> Option<(u64, u64)> {
    for site in body {
        if site["branch"]["to"] != "rfalse" || site["branch"]["when"] != false {
            continue;
        }
        let Some(open) = parent_bit(body, site, direct) else {
            continue;
        };
        for (guard, when) in guards(body, site) {
            if when && let Some(container) = parent_bit(body, guard, direct) {
                return Some((container, open));
            }
        }
    }
    None
}

impl Code<'_> {
    fn inventory(&self, vm: &Vm, fact: &Leaf, out: &mut Vec<Rule>) {
        let (Some(direct), Some(actor)) = (
            role(self.dispatcher, "direct"),
            role(self.dispatcher, "actor"),
        ) else {
            return;
        };
        let mem = vm.memory();
        let player = goal::global(mem, (actor - 16) as u8) as u16;
        let (id, gate) = match *fact {
            Leaf::Parent(id, dest) if player == dest => (id, None),
            Leaf::Flag(id, bit, set) => (id, Some((bit, set))),
            _ => return,
        };
        let parent = objects::parent(mem, id);
        if parent == 0 {
            return;
        }
        if let Some((bit, set)) = gate {
            self.attribute(
                id.into(),
                bit.into(),
                set,
                &format!("global:0={parent}"),
                out,
            );
            return;
        }
        let Some(noun) = nouns(self.ir, id.into()).into_iter().next() else {
            return;
        };
        for row in self.unary() {
            let Some(body) = row["handler"]["address"]
                .as_u64()
                .and_then(|addr| self.bodies.get(&addr))
            else {
                continue;
            };
            let helpers = body
                .iter()
                .flat_map(|i| rows(&i["call"]["targets"]))
                .filter_map(|t| self.bodies.get(&t.as_u64()?));
            for code in std::iter::once(body).chain(helpers) {
                let Some(site) = code.iter().find(|i| {
                    rows(&i["effects"]).iter().any(|e| {
                        e["kind"] == "move"
                            && e["object"]["variable"] == direct
                            && e["parent"]["variable"] == actor
                    })
                }) else {
                    continue;
                };
                let mut requires = self.direct_guards(code, site, direct, id.into());
                let mut room = parent;
                if let Some((kind, bit)) = container_gate(code, direct)
                    && kind < u64::from(objects::attributes(mem))
                    && objects::flag(mem, parent, kind as u8)
                {
                    room = objects::parent(mem, parent);
                    requires.push(flag(parent.into(), bit, true));
                    self.attribute(parent.into(), bit, true, &format!("global:0={room}"), out);
                }
                requires.push(format!("global:0={room}"));
                for verb in aliases(row) {
                    out.push(Rule {
                        command: format!("{verb} {noun}"),
                        requires: requires.clone(),
                        effects: vec![format!("in=#{id}:#{player}")],
                    });
                }
            }
        }
    }
}

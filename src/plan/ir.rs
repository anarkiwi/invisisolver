//! Ground a slice of the dezorkify ZIL sidecar against the original story.
mod coverage;
mod interactions;
pub(crate) use interactions::{Interactions, interactions};
mod facts;
mod globals;
mod handlers;
mod input;
mod moves;
mod safety;
mod slice;
mod sums;
pub(crate) use sums::{Sum, derive as sums};
mod timer;
mod world;
pub(super) use safety::Safety;
pub(super) use timer::Timer;
pub(super) use world::World;
pub(crate) use world::{Barrier, Crossings, Step};
#[cfg(test)]
mod tests;

use super::{Leaf, Model, Rule, Spec, Vm, roots};
use crate::{begin, goal, objects};
use anyhow::{Result, ensure};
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

fn guards<'a>(
    body: &'a [Value],
    site: &'a Value,
) -> impl Iterator<Item = (&'a Value, bool)> + Clone {
    rows(&site["guards"]).iter().filter_map(|g| {
        Some((
            body.iter().find(|i| i["pc"] == g["pc"])?,
            g["when"].as_bool()?,
        ))
    })
}

impl<'a> Code<'a> {
    fn exit_rooms(&self) -> BTreeSet<u64> {
        rows(&self.ir["exits"]["exits"])
            .iter()
            .flat_map(|e| [&e["object"], &e["to"]])
            .filter_map(Value::as_u64)
            .collect()
    }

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

    fn room_property(&self) -> Option<u64> {
        rows(&self.dispatcher["stages"])
            .iter()
            .flat_map(|s| rows(&s["sources"]))
            .find(|s| s["phase"] == "room")?["property"]
            .as_u64()
    }

    fn handler(&self, id: u64) -> Option<&'a [Value]> {
        let prop = rows(&self.dispatcher["stages"])
            .iter()
            .flat_map(|s| rows(&s["sources"]))
            .find(|s| s["phase"] == "direct")?["property"]
            .as_u64()?;
        self.property_handler(id, prop)
    }

    fn property_handler(&self, id: u64, prop: u64) -> Option<&'a [Value]> {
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
        let Some(noun) = handlers::phrase(self.ir, id) else {
            return;
        };
        let actions = self.door_actions(id, bit, set);
        let Some(direct) = role(self.dispatcher, "direct") else {
            return;
        };
        for row in self.unary() {
            let mut emit = |mut requires: Vec<String>| {
                if !scope.is_empty() {
                    requires.push(scope.to_owned());
                }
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

    fn return_edges(
        &self,
        exit: &Value,
        word: &str,
        scope: &str,
        output: &mut Vec<Rule>,
        doors: &mut BTreeSet<(u64, u64, bool, String)>,
        world: &mut World,
    ) {
        let Some(body) = exit["routine"].as_u64().and_then(|id| self.bodies.get(&id)) else {
            return;
        };
        for site in *body {
            if site["op"] != "ret" {
                continue;
            }
            let Some(to) = literal(&site["operands"][0])
                .filter(|n| rows(&exit["returns"]).iter().any(|x| x == n))
            else {
                continue;
            };
            let Some(dest) = object(self.ir, to) else {
                continue;
            };
            let mut requires = facts::requirements(self, body, site);
            world.record_return(self, exit, body, site, output.len(), requires.len());
            requires.push(scope.to_owned());
            for (test, when) in guards(body, site) {
                if test["op"] == "test_attr"
                    && let (Some(id), Some(bit)) =
                        (literal(&test["operands"][0]), literal(&test["operands"][1]))
                {
                    doors.insert((id, bit, when, scope.to_owned()));
                }
            }
            let mut effects = vec![format!("global:0={to}")];
            if let Some(name) = dest["name"].as_str().filter(|n| !n.is_empty()) {
                effects.push(format!("room={name}"));
            }
            output.push(Rule {
                command: word.to_string(),
                requires,
                effects,
            });
        }
    }

    fn exits(&self, output: &mut Vec<Rule>) -> World {
        let mut world = World::default();
        let exits = &self.ir["exits"];
        let mut doors = BTreeSet::new();
        for e in rows(&exits["exits"]) {
            let Some(from) = e["object"].as_u64() else {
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
            if e["kind"] == "routine" {
                self.return_edges(e, word, &scope, output, &mut doors, &mut world);
                continue;
            }
            let Some(to) = e["to"].as_u64() else { continue };
            let mut requires = vec![scope.clone()];
            let gate = match e["kind"].as_str() {
                Some("to") => None,
                Some("global") => {
                    let Some(var @ 16..=255) = e["global"].as_u64() else {
                        continue;
                    };
                    requires.push(format!("global:{}!=0", var - 16));
                    None
                }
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
                    Some((id, bit, set))
                }
                _ => continue,
            };
            if e["kind"] == "global" {
                world.record_global(self, e, output.len());
            } else {
                world.edge(from, to, word, gate, world::interception(self, e));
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
        world
    }
}

pub(super) fn load(ir: Value, vm: &mut Vm, spec: &Spec, inventory: bool) -> Result<Model> {
    if ir.get("schema").is_none() {
        return Ok(serde_json::from_value(ir)?);
    }
    from_ir(&ir, vm, spec, inventory)
}

pub(super) fn from_ir(ir: &Value, vm: &mut Vm, spec: &Spec, inventory: bool) -> Result<Model> {
    build(ir, vm, spec, inventory, None)
}

pub(super) fn build(
    ir: &Value,
    vm: &mut Vm,
    spec: &Spec,
    inventory: bool,
    recovery: Option<(&crate::parser::Syntax, &BTreeSet<usize>)>,
) -> Result<Model> {
    let code = decode(ir, vm)?;
    let dispatcher = code.dispatcher;
    ensure!(!dispatcher.is_null(), "missing unique dispatcher");
    let story_sha256 = vm.game.program.story().sha256();
    let mut rules = vec![];
    globals::rules(&code, &mut rules);
    let mut timers = vec![];
    let mut protections = Safety::default();
    let mut world = World::default();
    if vm.game.version() == 3 {
        timers = timer::discover(&code);
        world = code.exits(&mut rules);
        begin(vm, &[])?;
        let handlers = rules.len();
        handlers::rules(&code, vm, &mut rules)?;
        input::rules(&code, &mut rules);
        let (exits, actions) = rules.split_at_mut(handlers);
        world.bind_returns(&code, vm, exits, actions)?;
        protections = safety::derive(&code, vm, spec, &mut rules, recovery.is_some());
        let phases = spec.phases();
        let mut targets = BTreeSet::new();
        let mut goals = BTreeSet::new();
        for phase in &phases {
            let mut facts = vec![];
            roots(&phase.test, &mut facts)?;
            for fact in facts {
                goals.insert(fact.clone());
                code.flag_writer(vm, fact, &mut rules);
                if let Leaf::Parent(item, dest) = *fact {
                    targets.insert((item, dest));
                }
            }
        }
        let detached = targets
            .iter()
            .filter_map(|&(item, dest)| (dest == 0).then_some(item))
            .collect();
        handlers::removals(&code, vm, &detached, &mut rules);
        slice::regress(
            &code,
            vm,
            &goals,
            &protections.blocked,
            inventory,
            &mut rules,
        );
        for guard in rules.iter().flat_map(|rule| &rule.requires) {
            if guard.starts_with("in=")
                && let goal::Test::Leaf(Leaf::Parent(item, dest), _) =
                    goal::Test::atom(guard, vm.game.story(), vm)?
            {
                targets.insert((item, dest));
            }
        }
        if recovery.is_some() {
            protections.bind_arrivals(&code, vm, &mut targets);
        }
        world.bind(&code, vm, &targets);
        if let Some((syntax, winning)) = recovery {
            world.bind_outcomes(&code, winning);
            world.bind_access(&code, vm, &targets, syntax);
            world.bind_transport(&code, vm, syntax);
            world.bind_elevation(&code, vm, syntax);
            world.bind_boarding(&code, vm, &targets);
            world.bind_controls(&code, vm.memory(), syntax, &goals);
            world.bind_joint(&code, vm, syntax);
            world.bind_orders(&code, vm, syntax);
            world.bind_interlock(&code, vm, syntax, &goals);
        }
    }
    eprintln!(
        "ZIL IR {} rules from {} routines, {} countdown scans, {} actors, {} rooms",
        rules.len(),
        code.bodies.len(),
        timers.len(),
        world.actors.len(),
        world.rooms.len()
    );
    Ok(Model {
        story_sha256,
        rules,
        timers,
        protections,
        world,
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
    fn flag_writer(&self, vm: &Vm, fact: &Leaf, out: &mut Vec<Rule>) {
        if let Leaf::Flag(id, bit, set) = *fact {
            let parent = objects::parent(vm.memory(), id);
            if parent != 0 {
                self.attribute(
                    id.into(),
                    bit.into(),
                    set,
                    &format!("global:0={parent}"),
                    out,
                );
            }
        }
    }
}

fn decode<'a>(ir: &'a Value, vm: &Vm) -> Result<Code<'a>> {
    ensure!(
        matches!(rows(&ir["schema"]), [major,minor] if *major==1 && minor.as_u64().is_some_and(|v| v>=4)),
        "unsupported ZIL IR schema, expected 1.4 or later in major version 1"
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
        .unwrap_or(&Value::Null);
    Ok(Code {
        ir,
        dispatcher,
        bodies: rows(&ir["routines"])
            .iter()
            .filter_map(|r| Some((r["id"].as_u64()?, rows(&r["instructions"]))))
            .collect(),
    })
}

pub(crate) fn derive(story: &[u8], text: &str) -> Result<Value> {
    use serde_json::json;
    let mut vm = goal::boot(story, 1)?;
    let ir: Value = serde_json::from_str(text)?;
    let code = decode(&ir, &vm)?;
    let mut grounded = vec![];
    let mut rules = vec![];
    if !code.dispatcher.is_null() {
        globals::rules(&code, &mut grounded);
    }
    if vm.game.version() == 3 {
        begin(&mut vm, &[])?;
        code.exits(&mut grounded).transfers(&code, &vm, &mut rules);
        handlers::rules(&code, &vm, &mut grounded)?;
        input::rules(&code, &mut grounded);
    }
    rules.extend(grounded.into_iter().map(|r| json!(r)));
    let mut unresolved = 0;
    let moves = moves::Index::new(&code);
    for routine in rows(&ir["routines"]) {
        let body = rows(&routine["instructions"]);
        for site in body {
            let mut effects = vec![];
            for e in rows(&site["effects"]) {
                if let Some(atom) = facts::effect(e) {
                    effects.push(atom);
                } else if matches!(
                    e["kind"].as_str(),
                    Some("attribute" | "move" | "property" | "variable")
                ) {
                    unresolved += 1;
                    if e["kind"] == "move"
                        && let Some(id) = routine["id"].as_u64()
                    {
                        moves.derive(&code, id, site, &mut rules);
                    }
                }
            }
            if !effects.is_empty() {
                rules.push(json!({"routine":routine["id"],"pc":site["pc"],"requires":facts::requirements(&code,body,site),"effects":effects}));
            }
        }
    }
    Ok(json!({
        "version":1,"story_sha256":vm.game.program.story().sha256(),
        "dispatcher":code.dispatcher["routine"],"rules":rules,"sums":sums::derive(&ir),"unresolved_writes":unresolved
    }))
}

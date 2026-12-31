//! Find conditions that separate a desired write from a forbidden outcome.
use super::{Code, Leaf, Rule, Spec, Value, Vm, aliases, guards, literal, nouns, rows, timer};
use crate::plan::Window;
use crate::{
    goal::{self, Test},
    objects,
};
use std::collections::{BTreeSet, HashMap};

fn forbidden(test: &Test, pc: usize, text: &str) -> bool {
    match test {
        Test::Leaf(Leaf::Death, _) => goal::death_banner(text),
        Test::Leaf(Leaf::Pc(at), _) => *at == pc,
        Test::Leaf(Leaf::Text(needle), _) => text.contains(needle),
        Test::Any(items) => items.iter().any(|t| forbidden(t, pc, text)),
        _ => false,
    }
}

fn sinks(code: &Code, vm: &Vm, spec: &Spec) -> BTreeSet<u64> {
    let story = vm.game.program.story();
    let tests = spec.nevers();
    code.bodies
        .values()
        .flat_map(|body| body.iter())
        .filter_map(|site| {
            let pc = u32::try_from(site["pc"].as_u64()?).ok()?;
            let text = if matches!(site["op"].as_str(), Some("print" | "print_ret")) {
                story
                    .decode(pc)
                    .ok()
                    .and_then(|ins| ins.text)
                    .and_then(|at| story.text(at).ok())
                    .map(|(text, _)| text)
            } else {
                None
            };
            tests
                .iter()
                .any(|test| forbidden(test, pc as usize, text.as_deref().unwrap_or_default()))
                .then_some(u64::from(pc))
        })
        .collect()
}

fn condition(test: &Value, when: bool) -> Option<Leaf> {
    let arg = |i: usize| u16::try_from(literal(&test["operands"][i])?).ok();
    match test["op"].as_str()? {
        "jin" if when => Some(Leaf::Parent(arg(0)?, arg(1)?)),
        "test_attr" => Some(Leaf::Flag(arg(0)?, u8::try_from(arg(1)?).ok()?, when)),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Safety {
    pub(super) blocked: BTreeSet<u64>,
    pub(crate) activations: Vec<(Leaf, Leaf)>,
    disabled: HashMap<Leaf, Leaf>,
    pub guards: HashMap<Leaf, Vec<Leaf>>,
    arrivals: HashMap<u16, Arrival>,
    deadlines: HashMap<u16, BTreeSet<Deadline>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Deadline {
    stage: Option<(u8, i16)>,
    safe: Option<Leaf>,
}

struct Arrival {
    condition: Leaf,
    pc: usize,
    witnessed: std::cell::Cell<bool>,
}

// An early return can bypass a room handler that would move the actor away.
fn redirects(code: &Code, actor: u64, site: &Value) -> bool {
    let mut pending = vec![site];
    let mut seen = BTreeSet::new();
    while let Some(ins) = pending.pop() {
        if rows(&ins["effects"])
            .iter()
            .any(|e| e["kind"] == "move" && e["object"]["variable"] == actor)
        {
            return true;
        }
        for to in rows(&ins["call"]["targets"])
            .iter()
            .filter_map(Value::as_u64)
        {
            if seen.insert(to)
                && let Some(body) = code.bodies.get(&to)
            {
                pending.extend(*body);
            }
        }
    }
    false
}

fn bypass(code: &Code, body: &[Value], test: &Value, actor: u64) -> Option<(u16, usize)> {
    if test["op"] != "je" || test["branch"]["when"] != true || test["branch"]["to"] != "rfalse" {
        return None;
    }
    let [_, a, b] = rows(&test["operands"]) else {
        return None;
    };
    if !(a["variable"] == actor && b["variable"] == 16
        || a["variable"] == 16 && b["variable"] == actor)
    {
        return None;
    }
    let [origin] = rows(&test["origins"][0]) else {
        return None;
    };
    let pc = origin["result"].as_u64()?;
    let read = body
        .iter()
        .find(|s| s["pc"] == pc && s["op"] == "get_parent")?;
    let item = u16::try_from(literal(&read["operands"][0])?).ok()?;
    let site = body.iter().find(|site| {
        guards(body, site).any(|(g, yes)| !yes && g["pc"] == test["pc"])
            && redirects(code, actor, site)
    })?;
    Some((item, site["pc"].as_u64()? as usize))
}

impl Safety {
    pub(crate) fn disabled(&self, on: &Leaf, view: &goal::View) -> bool {
        self.disabled.get(on).is_some_and(|g| g.holds(view))
    }

    // Keep an active device that supplies the same room predicate as a
    // carried device whose handler rejects activation.
    pub(crate) fn substitute(&self, view: &goal::View) -> Option<&Leaf> {
        self.activations.iter().find_map(|(held, on)| {
            let Leaf::Flag(_, bit, _) = *on else {
                return None;
            };
            if !self.disabled(on, view) || !held.holds(view) || on.holds(view) {
                return None;
            }
            self.activations.iter().find_map(|(other, active)| {
                (matches!(*active,Leaf::Flag(_,b,_) if b==bit)
                    && active.holds(view)
                    && other.holds(view))
                .then_some(other)
            })
        })
    }

    pub(super) fn bind_arrivals(
        &mut self,
        code: &Code,
        vm: &Vm,
        targets: &mut BTreeSet<(u16, u16)>,
    ) {
        let Some(actor) = super::role(code.dispatcher, "actor") else {
            return;
        };
        let Some(property) = code.room_property() else {
            return;
        };
        let who = goal::global(vm.memory(), (actor - 16) as u8) as u16;
        let valid = 1..=vm.game.objects();
        if !valid.contains(&who) {
            return;
        }
        let rooms = code.exit_rooms();
        let origins: BTreeSet<_> = targets
            .iter()
            .map(|&(item, _)| objects::parent(vm.memory(), item))
            .collect();
        for room in origins
            .into_iter()
            .filter(|&id| rooms.contains(&u64::from(id)))
        {
            let Some(body) = code.property_handler(room.into(), property) else {
                continue;
            };
            if let Some((item, pc)) = body
                .iter()
                .find_map(|test| bypass(code, body, test, actor))
                .filter(|(v, _)| valid.contains(v))
            {
                self.arrivals.insert(
                    room,
                    Arrival {
                        condition: Leaf::Parent(item, who),
                        pc,
                        witnessed: Default::default(),
                    },
                );
                targets.insert((item, who));
            }
        }
    }

    pub(crate) fn redirects(&self) -> impl Iterator<Item = usize> + '_ {
        self.arrivals.values().map(|a| a.pc)
    }

    pub(crate) fn observe_arrival(&self, view: &goal::View) {
        for (&room, a) in &self.arrivals {
            if view.visited.contains(&a.pc) && goal::global(view.vm.memory(), 0) as u16 != room {
                a.witnessed.set(true);
            }
        }
    }

    pub(crate) fn approach(&self, vm: &Vm, fact: &Leaf) -> Option<&Leaf> {
        let Leaf::Parent(item, _) = *fact else {
            return None;
        };
        let mem = vm.memory();
        let room = objects::parent(mem, item);
        let arrival = self.arrivals.get(&room).filter(|a| a.witnessed.get())?;
        let guard @ Leaf::Parent(cargo, actor) = &arrival.condition else {
            return None;
        };
        let held = objects::parent(mem, *cargo);
        (held != *actor && held != room && room != goal::global(mem, 0) as u16).then_some(guard)
    }

    pub(in crate::plan) fn due<'a>(
        &'a self,
        timers: &[(Option<usize>, timer::Timer)],
        view: &goal::View,
    ) -> impl Iterator<Item = (Window, Option<&'a Leaf>)> {
        let mem = view.vm.memory();
        timers
            .iter()
            .enumerate()
            .flat_map(move |(id, (_, timer))| {
                timer
                    .windows(mem)
                    .map(move |(callback, ticks)| (id, callback, ticks))
            })
            .flat_map(move |(timer, callback, ticks)| {
                self.deadlines
                    .get(&callback)
                    .into_iter()
                    .flatten()
                    .filter_map(move |d| {
                        let repeats = match d.stage {
                            Some((slot, target)) => usize::try_from(
                                i32::from(target) - i32::from(goal::global(mem, slot)) - 1,
                            )
                            .ok()?,
                            None => 0,
                        };
                        Some((
                            Window {
                                timer,
                                ticks,
                                scans: repeats + usize::from(d.safe.is_some()),
                            },
                            d.safe.as_ref(),
                        ))
                    })
            })
    }
}

fn equality(test: &Value) -> Option<(u8, i16)> {
    let [var, value] = rows(&test["operands"]) else {
        return None;
    };
    (test["op"] == "je").then_some(())?;
    Some((
        u8::try_from(var["variable"].as_u64()?)
            .ok()?
            .checked_sub(16)?,
        u16::try_from(literal(value)?).ok()? as i16,
    ))
}

fn deadline(address: u64, body: &[Value], site: &Value) -> Option<(u16, Deadline)> {
    if !address.is_multiple_of(2) {
        return None;
    }
    let callback = u16::try_from(address / 2).ok()?;
    let mut stage = None;
    let mut safe = None;
    for (test, when) in guards(body, site) {
        if let Some((slot, value)) = equality(test) {
            let counter = body.iter().take_while(|i| i["pc"] != test["pc"]).any(|i| {
                i["op"] == "inc"
                    && rows(&i["guards"]).is_empty()
                    && literal(&i["operands"][0]) == Some(u64::from(slot) + 16)
            });
            if counter {
                if when {
                    stage = Some((slot, value));
                }
            } else if !when {
                safe = Some(Leaf::Global(slot, goal::Compare::Eq, value));
            }
        } else if let Some(fact) = condition(test, !when) {
            safe = Some(fact);
        }
    }
    if safe.is_none() && rows(&site["guards"]).len() > usize::from(stage.is_some()) {
        return None;
    }
    Some((callback, Deadline { stage, safe }))
}

fn alternatives(code: &Code, sinks: &BTreeSet<u64>, safety: &mut Safety) -> Vec<(Leaf, Leaf)> {
    let fatal: BTreeSet<_> = code
        .bodies
        .iter()
        .filter_map(|(&id, body)| {
            body.iter()
                .any(|i| i["pc"].as_u64().is_some_and(|pc| sinks.contains(&pc)))
                .then_some(id)
        })
        .collect();
    let mut pairs = vec![];
    for (&address, body) in &code.bodies {
        let mut blocked = BTreeSet::new();
        for site in *body {
            if site["pc"].as_u64().is_some_and(|pc| sinks.contains(&pc))
                || rows(&site["call"]["targets"])
                    .iter()
                    .any(|v| v.as_u64().is_some_and(|id| fatal.contains(&id)))
            {
                if let Some((callback, d)) = deadline(address, body, site) {
                    safety.deadlines.entry(callback).or_default().insert(d);
                }
                for (g, when) in guards(body, site) {
                    if let Some(pc) = g["pc"].as_u64() {
                        blocked.insert((pc, !when));
                    }
                }
            }
        }
        if blocked.is_empty() {
            continue;
        }
        for site in *body {
            for effect in rows(&site["effects"]).iter().filter_map(timer::fact) {
                for (g, when) in guards(body, site) {
                    if g["pc"]
                        .as_u64()
                        .is_some_and(|pc| blocked.contains(&(pc, when)))
                        && let Some(safe) = condition(g, when)
                        && effect != safe
                    {
                        pairs.push((effect.clone(), safe));
                    }
                }
            }
        }
    }
    pairs
}

fn writers(code: &Code, vm: &Vm, safe: &Leaf, output: &mut Vec<Rule>) {
    match *safe {
        Leaf::Flag(id, bit, _)
            if id > 0 && id <= vm.game.objects() && bit < objects::attributes(vm.memory()) =>
        {
            code.flag_writer(vm, safe, output)
        }
        Leaf::Parent(child, parent)
            if child > 0
                && parent > 0
                && child <= vm.game.objects()
                && parent <= vm.game.objects() =>
        {
            let Some(body) = code.handler(parent.into()) else {
                return;
            };
            let Some(noun) = nouns(code.ir, parent.into()).into_iter().next() else {
                return;
            };
            let room = objects::parent(vm.memory(), parent);
            if room == 0 {
                return;
            }
            for site in body {
                if !rows(&site["effects"])
                    .iter()
                    .filter_map(timer::fact)
                    .any(|effect| effect == *safe)
                {
                    continue;
                }
                let actions = code.actions(body, site);
                for row in code
                    .unary()
                    .filter(|r| r["action"].as_u64().is_some_and(|a| actions.contains(&a)))
                {
                    for verb in aliases(row) {
                        output.push(Rule {
                            command: format!("{verb} {noun}"),
                            requires: vec![format!("global:0={room}")],
                            effects: vec![format!("in=#{child}:#{parent}")],
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

pub(super) fn derive(
    code: &Code,
    vm: &Vm,
    spec: &Spec,
    output: &mut Vec<Rule>,
    destination: bool,
) -> Safety {
    let mut result = Safety::default();
    result.activations = portable(
        code,
        vm,
        output,
        destination.then_some(&mut result.disabled),
    );
    let sinks = sinks(code, vm, spec);
    for body in code.bodies.values() {
        exclude_after_sinks(body, &sinks, &mut result.blocked);
    }
    let mut pairs = alternatives(code, &sinks, &mut result);
    pairs.sort();
    pairs.dedup();
    let candidates: BTreeSet<_> = pairs
        .iter()
        .map(|(_, safe)| safe)
        .chain(
            result
                .deadlines
                .values()
                .flatten()
                .filter_map(|d| d.safe.as_ref()),
        )
        .collect();
    let mut supported = BTreeSet::new();
    for safe in candidates {
        let old = output.len();
        writers(code, vm, safe, output);
        if output.len() > old {
            supported.insert(safe.clone());
        }
    }
    for (effect, safe) in pairs {
        if supported.contains(&safe) {
            result.guards.entry(effect).or_default().push(safe);
        }
    }
    result
}

// A move recomputes a room predicate. Its false branch gates a random hazard.
// Look for a carried object's activation that refreshes the same predicate.
fn room_checks(code: &Code) -> BTreeSet<(u64, u64)> {
    let mut checks = BTreeSet::new();
    for body in code.bodies.values() {
        for random in body.iter().filter(|s| s["op"] == "random") {
            for (test, when) in guards(body, random) {
                if !when || test["op"] != "jz" {
                    continue;
                }
                let [origin] = rows(&test["origins"][0]) else {
                    continue;
                };
                let Some(pc) = origin["result"].as_u64() else {
                    continue;
                };
                let Some(call) = body.iter().find(|s| s["pc"] == pc) else {
                    continue;
                };
                if let [target] = rows(&call["call"]["targets"])
                    && call["call"]["arguments"][0]["variable"] == 16
                    && let Some(slot @ 16..=255) = call["store"].as_u64()
                    && let Some(helper) = target.as_u64()
                {
                    checks.insert((helper, slot));
                }
            }
        }
    }
    checks
}

fn disabled_by(code: &Code, item: u16, action: u64) -> Option<Leaf> {
    let body = code.handler(item.into())?;
    for stop in body
        .iter()
        .filter(|s| s["op"] == "print_ret" && code.actions(body, s).contains(&action))
    {
        for (test, yes) in guards(body, stop) {
            if let Some(flag @ Leaf::Flag(id, _, true)) = condition(test, yes)
                && id == item
                && body.iter().any(|resume| {
                    resume["op"] == "rfalse"
                        && code.actions(body, resume).contains(&action)
                        && guards(body, resume).any(|(t, w)| t["pc"] == test["pc"] && !w)
                })
            {
                return Some(flag);
            }
        }
    }
    None
}

fn portable(
    code: &Code,
    vm: &Vm,
    output: &mut Vec<Rule>,
    mut disabled: Option<&mut HashMap<Leaf, Leaf>>,
) -> Vec<(Leaf, Leaf)> {
    let mut options = BTreeSet::new();
    let Some(direct) = super::role(code.dispatcher, "direct") else {
        return vec![];
    };
    let Some(actor) = super::role(code.dispatcher, "actor") else {
        return vec![];
    };
    let who = goal::global(vm.memory(), (actor - 16) as u8) as u16;
    if !(1..=vm.game.objects()).contains(&who) {
        return vec![];
    }
    for (helper, slot) in room_checks(code) {
        let Some(body) = code.bodies.get(&helper) else {
            continue;
        };
        let bits = body
            .iter()
            .filter(|s| s["op"] == "test_attr" && s["operands"][0]["variable"] == 1)
            .filter_map(|s| literal(&s["operands"][1]))
            .collect::<BTreeSet<_>>();
        for row in code.unary() {
            let Some(class @ 0..=31) = row["slots"][0]["find"].as_u64() else {
                continue;
            };
            let Some(handler) = row["handler"]["address"]
                .as_u64()
                .and_then(|p| code.bodies.get(&p))
            else {
                continue;
            };
            for (i, site) in handler.iter().enumerate() {
                if site["op"] != "set_attr" || site["operands"][0]["variable"] != direct {
                    continue;
                }
                let Some(bit @ 0..=31) = literal(&site["operands"][1]) else {
                    continue;
                };
                if !bits.contains(&bit)
                    || !handler[i + 1..].iter().any(|s| {
                        s["store"] == slot
                            && s["call"]["arguments"][0]["variable"] == 16
                            && matches!(rows(&s["call"]["targets"]),[t] if *t==helper)
                    })
                {
                    continue;
                }
                for item in 1..=vm.game.objects() {
                    if objects::flag(vm.memory(), item, class as u8) {
                        options.insert((item, bit as u8));
                        if let Some(disabled) = disabled.as_deref_mut()
                            && let Some(action) = row["action"].as_u64()
                            && let Some(flag) = disabled_by(code, item, action)
                        {
                            disabled.insert(Leaf::Flag(item, bit as u8, true), flag);
                        }
                    }
                }
            }
        }
    }
    options
        .into_iter()
        .map(|(item, bit)| {
            code.attribute(
                item.into(),
                bit.into(),
                true,
                &format!("in=#{item}:#{who}"),
                output,
            );
            (Leaf::Parent(item, who), Leaf::Flag(item, bit, true))
        })
        .collect()
}

// Keep joins reached by any path that avoids a forbidden observation.
fn exclude_after_sinks(body: &[Value], sinks: &BTreeSet<u64>, blocked: &mut BTreeSet<u64>) {
    if !body
        .iter()
        .any(|i| i["pc"].as_u64().is_some_and(|pc| sinks.contains(&pc)))
    {
        return;
    }
    let mut graph = HashMap::new();
    for ins in body {
        let (Some(pc), Some(edges)) = (ins["pc"].as_u64(), ins["successors"].as_array()) else {
            return;
        };
        graph.insert(pc, edges);
    }
    let mut pending = vec![body[0]["pc"].as_u64().unwrap()];
    while let Some(pc) = pending.pop() {
        if !sinks.contains(&pc)
            && let Some(edges) = graph.remove(&pc)
        {
            pending.extend(edges.iter().filter_map(Value::as_u64));
        }
    }
    blocked.extend(graph.into_keys());
}

#[test]
fn unsafe_branch_preserves_join() {
    let body = serde_json::json!([
        {"pc":1,"successors":[2,4]}, {"pc":2,"successors":[3]},
        {"pc":3,"successors":[4]}, {"pc":4,"successors":[1]}
    ]);
    let mut blocked = BTreeSet::new();
    exclude_after_sinks(rows(&body), &BTreeSet::from([2]), &mut blocked);
    assert_eq!(blocked, BTreeSet::from([2, 3]));
}

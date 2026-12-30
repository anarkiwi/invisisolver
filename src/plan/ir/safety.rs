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
    pub guards: HashMap<Leaf, Vec<Leaf>>,
    deadlines: HashMap<u16, BTreeSet<Deadline>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Deadline {
    stage: Option<(u8, i16)>,
    safe: Option<Leaf>,
}

impl Safety {
    pub(crate) fn due<'a>(
        &'a self,
        timers: &[(usize, timer::Timer)],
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

pub(super) fn derive(code: &Code, vm: &Vm, spec: &Spec, output: &mut Vec<Rule>) -> Safety {
    let mut result = Safety::default();
    let mut pairs = alternatives(code, &sinks(code, vm, spec), &mut result);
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

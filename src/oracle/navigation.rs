//! Recover Suspended travel orders from actor position constraints.
use super::{Outcome, State, Target, Vm, play};
use crate::{actors::Actors, entry, grammar::properties, parent};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Instant};

struct Leg {
    start: usize,
    actor: u8,
    name: String,
    path: Vec<u8>,
    hold: bool,
}

fn legs(actors: &Actors, states: &[State], commands: &[&str]) -> Result<Vec<Leg>> {
    let mut addressed = None;
    let mut legs = Vec::new();
    for (i, cmd) in commands.iter().enumerate() {
        let body = if let Some((name, body)) = cmd.split_once(',') {
            addressed = actors
                .actors
                .iter()
                .find(|(_, n)| name.trim().eq_ignore_ascii_case(n));
            body
        } else {
            cmd
        };
        if !body
            .split_whitespace()
            .next()
            .is_some_and(|v| v.eq_ignore_ascii_case("go"))
        {
            continue;
        }
        let &(actor, ref name) =
            addressed.with_context(|| format!("unknown robot at turn {}", i + 1))?;
        legs.push(Leg {
            start: i,
            actor,
            name: name.clone(),
            path: vec![],
            hold: false,
        });
    }
    for k in 0..legs.len() {
        let id = legs[k].actor;
        let end = legs[k + 1..]
            .iter()
            .find(|l| l.actor == id)
            .map_or(states.len() - 1, |l| l.start);
        let leg = &mut legs[k];
        for s in &states[leg.start..=end] {
            let room = parent(&s.memory, id);
            ensure!(room != 0, "unplaced actor");
            if leg.path.last() == Some(&room) {
                leg.hold = true;
                break;
            }
            leg.path.push(room);
        }
    }
    Ok(legs)
}

impl Leg {
    fn candidates(&self, actors: &Actors, vm: &Vm, state: &State) -> Vec<String> {
        let mut orders = BTreeSet::new();
        let dest = *self.path.last().unwrap();
        let mut label = vm.get_object_name(dest.into()).to_ascii_lowercase();
        while !label.is_empty() {
            orders.insert(format!("{},go to {label}", self.name));
            if let Some(pos) = label.rfind(' ') {
                label.truncate(pos)
            } else {
                break;
            }
        }
        for noun in &actors.nouns[dest as usize] {
            orders.insert(format!("{},go to {noun}", self.name));
        }
        for (prop, _) in properties(&state.memory, entry(&state.memory, self.path[0])) {
            if let Some(dir) = actors.directions.get(&prop) {
                orders.insert(format!("{},{dir}", self.name));
            }
        }
        let mut orders: Vec<_> = orders.into_iter().collect();
        orders.sort_by_key(|s| (s.contains("go to"), std::cmp::Reverse(s.len())));
        if self.path.len() == 1 {
            orders.insert(0, "wait".into());
        }
        orders
    }

    fn arrives(
        &self,
        vm: &mut Vm,
        state: &State,
        target: &Target,
        order: &str,
        during: &[String],
    ) -> Result<bool> {
        let mut s = state.clone();
        for input in std::iter::once(order).chain(during.iter().map(String::as_str)) {
            let Outcome::Next(next) = target.check(play(vm, &s, input, &target.goal, false)?)
            else {
                return Ok(false);
            };
            s = next;
        }
        Ok(parent(&s.memory, self.actor) == *self.path.last().unwrap())
    }
}

// Check arrival and the first stationary prompt when one was observed.
fn assemble(
    vm: &mut Vm,
    target: &Target,
    initial: &State,
    plan: &mut [String],
    legs: &[Leg],
    options: &[Vec<String>],
) -> Result<usize> {
    let mut required = vec![Vec::new(); plan.len()];
    for leg in legs {
        let end = leg.start + leg.path.len() - 1;
        let dest = *leg.path.last().unwrap();
        required[end].push((leg.actor, dest));
        if leg.hold {
            required[end + 1].push((leg.actor, dest));
        }
    }
    let mut rejected = 0;
    let mut budget = 0;
    loop {
        let mut cutoff = false;
        let mut deviations = 0;
        let mut choices = Vec::new();
        let mut state = initial.clone();
        let mut i = 0;
        let mut k = 0;

        loop {
            if k < legs.len() && legs[k].start == i {
                choices.push((k, 0, state.clone(), deviations));
                plan[i].clone_from(&options[k][0]);
                k += 1;
            }
            match target.check(play(vm, &state, &plan[i], &target.goal, false)?) {
                Outcome::Hit if i + 1 == plan.len() => return Ok(rejected),
                Outcome::Next(next)
                    if i + 1 < plan.len()
                        && required[i + 1]
                            .iter()
                            .all(|&(actor, dest)| parent(&next.memory, actor) == dest) =>
                {
                    state = next;
                    i += 1;
                }
                _ => {
                    rejected += 1;
                    loop {
                        let Some((slot, idx, s, prior)) = choices.pop() else {
                            ensure!(cutoff, "no composition reached goal");
                            budget += 1;
                            eprintln!(
                                "search allowing {budget} changed choices after {rejected} rejections"
                            );
                            break;
                        };
                        if let Some(command) = options[slot].get(idx + 1) {
                            if prior >= budget {
                                cutoff = true;
                                continue;
                            }
                            deviations = prior + 1;
                            choices.push((slot, idx + 1, s.clone(), prior));
                            k = slot + 1;
                            i = legs[slot].start;
                            state = s;
                            plan[i].clone_from(command);
                            break;
                        }
                    }
                    if choices.is_empty() {
                        break;
                    }
                }
            }
        }
    }
}

fn compress(
    vm: &mut Vm,
    target: &Target,
    initial: &State,
    plan: &mut [String],
) -> Result<Vec<usize>> {
    let mut keep: Vec<_> = (0..plan.len()).collect();
    let timer = Instant::now();
    let mut probes = 0;
    loop {
        let before = keep.len();
        let mut changed = false;
        let mut s = initial.clone();
        let mut i = 0;
        while i < keep.len() {
            probes += 1;
            if target.reaches(vm, &s, keep[i + 1..].iter().map(|&j| plan[j].as_str()))? {
                keep.remove(i);
            } else {
                let pos = keep[i];
                if plan[pos] != "wait"
                    && target.reaches(
                        vm,
                        &s,
                        std::iter::once("wait")
                            .chain(keep[i + 1..].iter().map(|&j| plan[j].as_str())),
                    )?
                {
                    plan[pos] = "wait".into();
                    changed = true;
                }
                match target.check(play(vm, &s, &plan[pos], &target.goal, false)?) {
                    Outcome::Next(next) => s = next,
                    Outcome::Hit => {
                        keep.truncate(i + 1);
                        break;
                    }
                    Outcome::End => anyhow::bail!("replay diverged"),
                }
                i += 1;
            }
        }
        eprintln!(
            "compression {}/{} retained, {:.1} probes/s",
            keep.len(),
            plan.len(),
            probes as f64 / timer.elapsed().as_secs_f64()
        );
        if !changed && before == keep.len() {
            return Ok(keep);
        }
    }
}

pub(super) fn report(
    story: &[u8],
    target: &Target,
    states: &[State],
    commands: &[&str],
    seed: u32,
    fresh: impl Fn() -> Vm + Sync,
) -> Result<Value> {
    let timer = Instant::now();
    let mut vm = fresh();
    let actors = Actors::parse(story, &vm)?;
    let legs = legs(&actors, states, commands)?;
    let mut plan: Vec<_> = commands.iter().map(|s| s.to_string()).collect();
    for leg in &legs {
        plan[leg.start].clear();
    }
    let mut choices = Vec::new();
    for leg in legs.iter().rev() {
        let i = leg.start;
        let state = &states[i];
        let during = &plan[i + 1..i + leg.path.len().max(2) - 1];
        ensure!(
            i + 1 < states.len(),
            "final navigation has no observed destination"
        );
        vm.resume_prompt(&states[i + 1]);
        let expected = vm.options.rand_seed;
        let mut options = leg
            .candidates(&actors, &vm, state)
            .into_par_iter()
            .map_init(&fresh, |v, order| {
                if !leg.arrives(v, state, target, &order, during)? {
                    return Ok(None);
                }
                play(v, state, &order, &target.goal, false)?;
                Ok(Some((v.options.rand_seed != expected, order)))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        options.sort_by_key(|(changed, _)| *changed);
        let options: Vec<_> = options.into_iter().map(|(_, cmd)| cmd).collect();
        let order = options.first().with_context(|| {
            format!(
                "no route for {} at turn {} to {:?}",
                leg.name,
                i + 1,
                leg.path
            )
        })?;
        plan[i] = order.clone();
        choices.push(options);
        eprintln!(
            "routes {}/{} {:.1}/s",
            choices.len(),
            legs.len(),
            choices.len() as f64 / timer.elapsed().as_secs_f64()
        );
    }

    choices.reverse();
    let rejected = assemble(&mut vm, target, &states[0], &mut plan, &legs, &choices)?;
    let mut prompts = vec![states[0].clone()];
    for input in &plan[..plan.len() - 1] {
        let Outcome::Next(next) = target.check(play(
            &mut vm,
            prompts.last().unwrap(),
            input,
            &target.goal,
            false,
        )?) else {
            anyhow::bail!("early termination")
        };
        prompts.push(next);
    }
    let mut slots = Vec::new();
    for (leg, options) in legs.iter().zip(&choices) {
        let i = leg.start;
        let state = &prompts[i];
        let order = &plan[i];
        let during = &plan[i + 1..i + leg.path.len().max(2) - 1];
        let mut probe = vec!["wait".to_owned(); during.len()];
        let mut support = Vec::new();
        if !leg.arrives(&mut vm, state, target, order, &probe)? {
            probe.clone_from_slice(during);
            ensure!(
                leg.arrives(&mut vm, state, target, order, &probe)?,
                "changed local context at {}",
                i + 1
            );
            for j in 0..during.len() {
                probe[j] = "wait".into();
                if !leg.arrives(&mut vm, state, target, order, &probe)? {
                    probe[j].clone_from(&during[j]);
                    support.push(i + j + 2);
                }
            }
        }
        let path: Vec<_> = prompts[i..i + leg.path.len()]
            .iter()
            .map(|s| parent(&s.memory, leg.actor))
            .collect();
        slots.push(json!({
            "turn":i+1, "actor":leg.name,"path":leg.path,"replay_path":path,
            "replacement":order,"options":options,"support":support, "hold":leg.hold
        }));
    }
    let rooms: std::collections::BTreeMap<_, _> = legs
        .iter()
        .flat_map(|l| l.path.iter())
        .map(|&id| (id, vm.get_object_name(id.into())))
        .collect();
    let mut reduced = plan.clone();
    let keep = compress(&mut vm, target, &states[0], &mut reduced)?;
    let compact: Vec<_> = keep.iter().map(|&i| &reduced[i]).collect();
    let turns: Vec<_> = keep.iter().map(|i| i + 1).collect();
    Ok(
        json!({"seed":seed,"rooms":rooms,"slots":slots,"commands":plan,"rejected":rejected,"compact":compact,"retained":turns}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{Mode, report};

    #[test]
    fn concurrent_travel() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let script = "sensa,go to sub supply\npoet,go to weather control\nsensa,take ramp";
        let result = report(&story, "Taken.", script, 1, Mode::Navigate)?;
        assert_eq!(result["slots"][0]["path"].as_array().unwrap().len(), 3);
        assert_eq!(result["slots"][0]["support"], json!([]));
        assert_eq!(result["compact"][1], "wait");
        assert_eq!(result["compact"][2], "sensa,take ramp");
        Ok(())
    }
    #[test]
    fn backtrack_after_missed_arrival() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let mut vm = crate::machine(&story, 1);
        let actors = Actors::parse(&story, &vm)?;
        let target = Target {
            goal: crate::Goal::Text("Taken.".into()),
            relations: None,
        };
        let Outcome::Next(initial) = crate::advance(&mut vm, &target.goal, false)? else {
            unreachable!()
        };
        let travel = "sensa,go to sub supply room";
        let Outcome::Next(middle) = play(&mut vm, &initial, travel, &target.goal, false)? else {
            unreachable!()
        };
        let Outcome::Next(end) = play(&mut vm, &middle, "wait", &target.goal, false)? else {
            unreachable!()
        };
        let legs = legs(
            &actors,
            &[initial.clone(), middle, end],
            &[travel, "wait", "sensa,take ramp"],
        )?;
        let mut plan = [String::new(), "wait".into(), "sensa,take ramp".into()];
        let mut run = |options| assemble(&mut vm, &target, &initial, &mut plan, &legs, &[options]);
        assert!(run(vec!["wait".to_owned()]).is_err());
        assert_eq!(run(vec!["wait".to_owned(), travel.to_owned()])?, 2);
        assert_eq!(plan[0], travel);
        Ok(())
    }
}

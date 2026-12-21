//! Regress a winning continuation through forked prompt transitions.
use super::{Outcome, State, Target, Vm, advance, play, refine};
use crate::{World, actors::Actors, entry, graph::observe, parent};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

type Pool = BTreeMap<String, Vec<String>>;

fn build_pool(text: &str, robots: &Actors, vm: &Vm, story: &[u8]) -> Pool {
    let mut pool = Pool::new();
    let mut groups: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    for id in 1..robots.nouns.len() {
        let word = vm.get_object_name(id as u16).to_ascii_lowercase();
        if vm.entries().contains_key(&word) {
            groups
                .entry(parent(story, id as u8))
                .or_default()
                .insert(word);
        }
    }
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let commands = if let Some(body) = line.strip_prefix("*,") {
            robots
                .actors
                .iter()
                .map(|(_, name)| format!("{name},{body}"))
                .collect()
        } else {
            vec![line.to_owned()]
        };
        for cmd in commands {
            if cmd.contains("{object}") {
                for words in groups.values() {
                    let choices: Vec<_> = words
                        .iter()
                        .map(|word| cmd.replace("{object}", word))
                        .collect();
                    for choice in &choices {
                        pool.insert(choice.clone(), choices.clone());
                    }
                }
            } else {
                pool.entry(cmd).or_default();
            }
        }
    }
    pool
}

fn wins(target: &Target, vm: &mut Vm, mut state: State, suffix: &[String]) -> Result<bool> {
    for (i, c) in suffix.iter().enumerate() {
        match target.check(play(vm, &state, c, &target.goal, false)?) {
            Outcome::Hit => return Ok(i + 1 == suffix.len()),
            Outcome::End => return Ok(false),
            Outcome::Next(next) => state = next,
        }
    }
    Ok(false)
}

fn fixed(cmd: &str, robots: &Actors) -> bool {
    cmd == "wait"
        || cmd.split_once(',').is_some_and(|(_, body)| {
            body.trim().starts_with("go ") || robots.directions.values().any(|d| d == body.trim())
        })
}

pub(super) fn learn(
    story: &[u8],
    target: &Target,
    states: &[State],
    commands: &[&str],
    seed: u32,
    fresh: impl Fn() -> Vm + Sync,
    text: &str,
) -> Result<Value> {
    let start = Instant::now();
    let mut vm = fresh();
    let robots = Actors::parse(story, &vm)?;
    let pool = build_pool(text, &robots, &vm, story);
    let base = entry(story, 1);
    let end = base + World::read(story)?.objects.len();
    let layout: Vec<_> = commands
        .iter()
        .map(|&c| fixed(c, &robots).then_some(c))
        .collect();
    let mut suffix = Vec::<String>::new();
    let mut live = BTreeSet::new();
    let mut rows = vec![];
    for (i, state) in states.iter().enumerate().rev() {
        let mut probes = 0usize;
        let mut facts = vec![];
        let command = if let Some(input) = layout[i] {
            input.to_owned()
        } else if wins(target, &mut vm, state.clone(), &suffix)? {
            rows.push(json!({"turn":i+1,"removed":true}));
            continue;
        } else {
            let mut candidates: BTreeSet<_> = pool.keys().cloned().collect();
            candidates.extend(
                robots
                    .actions(&state.memory)
                    .into_iter()
                    .filter(|c| !fixed(c, &robots)),
            );
            candidates.extend(["look".into(), "wait".into()]);
            if let (Some(next), Outcome::Next(control)) = (
                states.get(i + 1),
                play(&mut vm, state, "look", &target.goal, false)?,
            ) {
                for &x in &live {
                    if (base..end).contains(&x)
                        && (x - base) % 9 < 5
                        && next.memory[x] != control.memory[x]
                    {
                        facts.push((x, next.memory[x]));
                    }
                }
            }
            let mut outcomes = candidates
                .into_par_iter()
                .map_init(&fresh, |v, cmd| -> Result<_> {
                    let outcome = target.check(play(v, state, &cmd, &target.goal, false)?);
                    let cost = match &outcome {
                        Outcome::Next(s) => facts
                            .iter()
                            .filter(|&&(x, value)| s.memory[x] != value)
                            .count(),
                        _ => 0,
                    };
                    Ok((cmd, outcome, cost))
                })
                .collect::<Result<Vec<_>>>()?;
            probes = outcomes.len();
            outcomes.sort_by(|(a, _, x), (b, _, y)| {
                let key =
                    |s: &String, c: usize| (!matches!(s.as_str(), "look" | "wait"), c, s.len());
                key(a, *x).cmp(&key(b, *y)).then(a.cmp(b))
            });
            let mut selected = None;
            for (cmd, outcome, _) in outcomes {
                let accepted = match outcome {
                    Outcome::Hit => suffix.is_empty(),
                    Outcome::Next(next) => wins(target, &mut vm, next, &suffix)?,
                    Outcome::End => false,
                };
                if accepted {
                    selected = Some(cmd);
                    break;
                }
            }
            selected.with_context(|| format!("no producer at turn {} for {:?}", i + 1, facts))?
        };
        let run = observe(&mut vm, state, &command, &target.goal, false, true)?
            .pop()
            .unwrap();
        let mut differences = Vec::new();
        if let (Some(expected), Outcome::Next(actual)) = (states.get(i + 1), &run.result) {
            for at in base..end {
                let field = (at - base) % 9;
                if field < 5 && expected.memory[at] != actual.memory[at] {
                    differences.push(json!({
                        "object":(at-base)/9+1,"field":field,
                        "expected":expected.memory[at],"actual":actual.memory[at]
                    }));
                }
            }
        }
        for (at, _) in run.writes {
            live.remove(&at);
        }
        live.extend(run.reads);
        rows.push(json!({
            "turn":i+1,"fixed":layout[i].is_some(),"input":command,"candidates":probes,
            "facts":facts,"object_differences":differences
        }));
        suffix.insert(0, command);
        eprintln!(
            "select {}/{} {:.1} turns/s",
            commands.len() - i,
            commands.len(),
            (commands.len() - i) as f64 / start.elapsed().as_secs_f64()
        );
    }
    ensure!(
        wins(target, &mut vm, states[0].clone(), &suffix)?,
        "regressed plan missed goal"
    );
    rows.reverse();
    let alternatives: Vec<_> = suffix
        .iter()
        .map(|c| pool.get(c).cloned().unwrap_or_default())
        .collect();
    Ok(
        json!({"story":refine::identity(story),"seed":seed,"commands":suffix,"alternatives":alternatives,"steps":rows,"pool":pool.len()}),
    )
}

pub(super) fn execute(
    story: &[u8],
    target: &Target,
    script: &str,
    seed: u32,
    vm: &mut Vm,
) -> Result<Value> {
    let data: Value = serde_json::from_str(script)?;
    ensure!(
        data["story"] == json!(refine::identity(story)),
        "story mismatch"
    );
    let mut plan: Vec<String> = serde_json::from_value(data["commands"].clone())?;
    let alternatives: Vec<Vec<String>> = serde_json::from_value(data["alternatives"].clone())?;
    ensure!(
        !plan.is_empty() && plan.len() == alternatives.len(),
        "invalid plan"
    );
    let Outcome::Next(mut s) = advance(vm, &target.goal, false)? else {
        anyhow::bail!("expected prompt")
    };
    let mut stack = Vec::new();
    let mut i = 0;
    let mut probes = 0usize;
    let start = Instant::now();
    loop {
        if !alternatives[i].is_empty() {
            stack.push((i, s.clone(), 0));
            plan[i].clone_from(&alternatives[i][0]);
        }
        loop {
            probes += 1;
            if probes.is_power_of_two() {
                eprintln!(
                    "execute {}/{} {probes} probes {:.1}/s",
                    i + 1,
                    plan.len(),
                    probes as f64 / start.elapsed().as_secs_f64()
                );
            }
            match target.check(play(vm, &s, &plan[i], &target.goal, false)?) {
                Outcome::Next(next) if i + 1 < plan.len() => {
                    s = next;
                    i += 1;
                    break;
                }
                Outcome::Hit if i + 1 == plan.len() => {
                    eprintln!(
                        "execute {}/{} {probes} probes {:.1}/s",
                        i + 1,
                        plan.len(),
                        probes as f64 / start.elapsed().as_secs_f64()
                    );
                    return Ok(json!({"commands":plan,"seed":seed,"probes":probes}));
                }
                _ => loop {
                    let (j, from, k) = stack.pop().context("exhausted template bindings")?;
                    if let Some(c) = alternatives[j].get(k + 1) {
                        stack.push((j, from.clone(), k + 1));
                        i = j;
                        s = from;
                        plan[j].clone_from(c);
                        break;
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{Mode, report};

    #[test]
    fn recover_missing_pickup_and_backtrack() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let demo = "sensa,go to sub supply room\nwait\nsensa,take ramp\nsensa,drop ramp";
        let mut data = report(
            &story,
            "Dropped.",
            demo,
            1,
            Mode::Select("*,look\n*,examine {object}".into()),
        )?;
        assert_eq!(data["commands"][2], "sensa,get wedge");
        assert_eq!(data["commands"][3], "sensa,drop wedge");
        assert!(!data["steps"][2]["facts"].as_array().unwrap().is_empty());
        assert_eq!(data["steps"][2]["object_differences"], json!([]));
        data["alternatives"][2] = json!(["look", "sensa,get wedge"]);
        data["alternatives"][3] = json!(["look", "sensa,drop wedge"]);
        let execute = |p: &Value| report(&story, "Dropped.", &p.to_string(), 2, Mode::Execute);
        let replay = execute(&data)?;
        assert_eq!(replay["commands"], data["commands"]);
        assert!(replay["probes"].as_u64().unwrap() > 4);
        data["alternatives"][2] = json!(["look"]);
        assert!(execute(&data).is_err());
        data["story"] = json!([]);
        assert!(execute(&data).unwrap_err().to_string().contains("mismatch"));
        Ok(())
    }

    #[test]
    fn pinned_seed_and_legacy_policy() -> Result<()> {
        assert_eq!(super::super::saved_seed(r#"{"seed":123456}"#)?, 123456);
        assert_eq!(super::super::saved_seed("{}")?, 1);
        assert!(super::super::saved_seed(r#"{"seed":-1}"#).is_err());
        Ok(())
    }

    #[test]
    fn remove_superfluous_order() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let demo = "poet,look\nsensa,go to sub supply room\nwait\nsensa,take ramp";
        let result = report(&story, "Taken.", demo, 1, Mode::Select(String::new()))?;
        assert_eq!(result["steps"][0]["removed"], true);
        assert_eq!(result["commands"].as_array().unwrap().len(), 3);
        Ok(())
    }
}

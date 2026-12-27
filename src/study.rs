//! One policy on a suite of cases, as measurements for the development coordinator.
use crate::{
    search::{Goal, Outcome, Policy, Search, Work, advance, play},
    vm::{Game, Vm},
};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    story: String,
    seed: u32,
    goal: String,
    commands: Vec<String>,
    depth: usize,
    budget: usize,
}

fn evaluate(case: &Case, story: &[u8], policy: &str) -> Result<Value> {
    let game = Game::new(story)?;
    let (goal, watch) = (Goal::Text(case.goal.clone()), BTreeSet::new());
    let mut vm = Vm::new(&game, case.seed);
    let (Outcome::Next(start), _) = advance(&mut vm, &goal, &watch)? else {
        bail!("expected initial prompt")
    };
    let search = Search {
        game: &game,
        seed: case.seed,
        goal: &goal,
        policy: Policy::parse(policy)?,
        commands: &case.commands,
        states: case.budget.saturating_add(1),
        budget: case.budget,
    };
    let mut work = Work::default();
    let route = search.route(start.clone(), case.depth, &mut work)?;
    let stop = if route.is_some() {
        "goal"
    } else if work.turns == case.budget {
        "budget"
    } else if work.depth == case.depth {
        "depth"
    } else {
        "frontier"
    };
    let mut results = Vec::new();
    if let Some(route) = &route {
        let mut vm = Vm::new(&game, case.seed);
        let (mut outcome, mut turn) = advance(&mut vm, &goal, &watch)?;
        for command in route {
            let Outcome::Next(state) = outcome else {
                bail!("unexpected replay stop")
            };
            (outcome, turn) = play(&mut vm, &state, command, &goal, &watch)?;
        }
        ensure!(matches!(outcome, Outcome::Hit), "goal failed replay");
        results.push(json!({"commands": route, "hit": true, "output": turn.text}));
    }
    Ok(json!({
        "story_sha256": game.program.story().sha256(),
        "seed": case.seed,
        "turns": work.turns,
        "executed": work.executed,
        "stop": stop,
        "results": results,
        "policy": policy,
        "verified_length": route.map(|r| r.len()),
    }))
}

/// The measurements of one policy on every case of a suite.
fn report(path: &str, policy: &str) -> Result<Value> {
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(!cases.is_empty(), "empty suite");
    let mut names = HashSet::new();
    let mut rows = Vec::new();
    for case in &cases {
        ensure!(
            !case.name.is_empty()
                && names.insert(&case.name)
                && case.budget > 0
                && case.depth > 0
                && !case.commands.is_empty()
                && !case.goal.is_empty(),
            "invalid or duplicate case {}",
            case.name
        );
        eprintln!("case {}/{} {}", rows.len() + 1, cases.len(), case.name);
        let result = evaluate(case, &fs::read(&case.story)?, policy)?;
        rows.push(json!({"case": case, "result": result}));
    }
    Ok(json!({"cases": rows}))
}

pub(crate) fn run(path: &str, policy: &str) -> Result<()> {
    println!("{}", report(path, policy)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policies_report_replayed_routes_and_work() -> Result<()> {
        let stop = |policy: &str| -> Result<Vec<Value>> {
            let rows = report("tests/study.json", policy)?["cases"].take();
            Ok(rows
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    let (case, result) = (&row["case"], &row["result"]);
                    assert!(result["turns"].as_u64() <= result["executed"].as_u64());
                    assert!(result["executed"].as_u64() <= case["budget"].as_u64());
                    if result["stop"] == "goal" {
                        let route = result["results"][0]["commands"].as_array().unwrap();
                        assert_eq!(result["verified_length"], route.len());
                        assert!(route.len() as u64 <= case["depth"].as_u64().unwrap());
                    }
                    result["stop"].clone()
                })
                .collect())
        };
        assert_eq!(stop("exact")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("world-globals")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("world")?, ["frontier", "frontier", "frontier"]);
        assert!(report("tests/study.json", "all").is_err());
        assert!(report("Cargo.toml", "exact").is_err());
        Ok(())
    }
}

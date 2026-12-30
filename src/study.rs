//! One policy on a suite of cases, as measurements for the development coordinator.
use crate::{
    goal::death_banner,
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
    let mut work = Work {
        report: true,
        ..Work::default()
    };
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
            ensure!(
                !search.policy.avoids_death() || !death_banner(&turn.text),
                "death during replay"
            );
        }
        ensure!(matches!(outcome, Outcome::Hit), "goal failed replay");
        results.push(json!({"commands": route, "hit": true, "output": turn.text}));
    }
    Ok(json!({
        "story_sha256": game.program.story().sha256(),
        "seed": case.seed,
        "turns": work.turns,
        "levels": work.levels,
        "resolutions": work.resolutions,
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
        assert_eq!(stop("guided")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("discovery")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("exact")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("world-globals")?, ["goal", "goal", "goal"]);
        assert_eq!(stop("world")?, ["frontier", "frontier", "frontier"]);
        assert!(report("tests/study.json", "all").is_err());
        assert!(report("Cargo.toml", "exact").is_err());
        Ok(())
    }

    #[test]
    fn discover_protection_and_retry_the_same_command() -> Result<()> {
        let run = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| report("tests/study-discovery.json", "discovery"))
        };
        let result = run(1)?;
        assert_eq!(result, run(3)?);
        let tower = &result["cases"][0]["result"];
        assert_eq!(
            tower["results"][0]["commands"],
            json!(["open", "take", "wear", "cross", "ring"])
        );
        let links = tower["resolutions"].as_array().unwrap();
        assert_eq!(links.len(), 4);
        assert_eq!(tower["levels"][0]["candidate_links"], 0);
        assert_eq!(tower["levels"][1]["candidate_links"], 1);
        for (link, (a, b, why)) in links.iter().zip([
            (6, 5, "idle"),
            (5, 4, "idle"),
            (4, 3, "death"),
            (3, 2, "idle"),
        ]) {
            assert_eq!(link["producer"], a);
            assert_eq!(link["consumer"], b);
            assert_eq!(link["blocked"], why);
            assert_ne!(link["changes"][0][1], link["changes"][0][2]);
        }
        let census = &result["cases"][1]["result"];
        assert_eq!(census["stop"], "depth");
        assert_eq!(census["levels"][0]["deaths"], 1);
        assert_eq!(census["levels"][1]["skipped_deaths"], 1);
        assert_eq!(census["levels"][3]["skipped_deaths"], 0);
        assert_eq!(census["levels"][4]["fresh"], 0);
        let exact = report("tests/study-discovery.json", "exact")?;
        let control = &exact["cases"][1]["result"];
        assert!(control["levels"][4]["fresh"].as_u64().unwrap() > 0);
        assert!(census["executed"].as_u64() < control["executed"].as_u64());
        for row in [tower, census, control] {
            let mut total = 0;
            for level in row["levels"].as_array().unwrap() {
                let count = |key: &str| level[key].as_u64().unwrap();
                let classified: u64 = ["fresh", "duplicates", "deaths", "idle", "ended", "hits"]
                    .into_iter()
                    .map(count)
                    .sum();
                assert_eq!(classified, count("executed"));
                assert_eq!(classified + count("skipped"), 7 * count("frontier"));
                total += classified;
            }
            assert_eq!(row["executed"], total);
        }
        Ok(())
    }

    #[test]
    fn death_precedes_a_hit_and_warnings_are_safe() -> Result<()> {
        let story = fs::read("target/hazard.z3")?;
        let case = Case {
            name: "banner".into(),
            story: "target/hazard.z3".into(),
            seed: 1,
            goal: "You have died".into(),
            commands: vec!["risk".into(), "safe".into()],
            depth: 1,
            budget: 2,
        };
        let row = evaluate(&case, &story, "discovery")?;
        assert_eq!(row["results"][0]["commands"], json!(["safe"]));
        assert_eq!(row["levels"][0]["deaths"], 1);
        let limited = evaluate(&Case { budget: 1, ..case }, &story, "discovery")?;
        assert_eq!(limited["stop"], "budget");
        assert_eq!(limited["levels"][0]["executed"], 1);
        Ok(())
    }

    #[test]
    fn protect_before_a_scheduled_loss_and_recover_locals() -> Result<()> {
        let run = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| report("tests/study-navigation.json", "guided"))
        };
        let rows = run(1)?;
        assert_eq!(rows, run(3)?);
        let result = |i: usize| &rows["cases"][i]["result"];
        for i in [0, 3] {
            let row = result(i);
            assert_eq!(
                row["results"][0]["commands"],
                json!(["seal", "east", "ring"])
            );
            let start = &row["levels"][0];
            assert_eq!(start["deaths"], usize::from(i == 0));
            assert_eq!(start["ended"], usize::from(i == 3));
            assert_eq!(start["hazards"], 1);
            assert_eq!(start["protections"][0]["command"], 6);
            assert_eq!(start["protections"][0]["remaining"], 1);
            assert_eq!(start["postponed"], 3);
            assert_eq!(row["levels"][1]["frontier"], 1);
            assert!(row["levels"][1]["survived"].as_u64().unwrap() > 0);
        }
        for i in [1, 2] {
            let row = result(i);
            assert_eq!(row["results"][0]["commands"], json!(["tune", "read"]));
            let levels = row["levels"].as_array().unwrap();
            let reused = levels
                .iter()
                .filter(|l| l["fallback"] == true)
                .map(|l| l["reused"].as_u64().unwrap())
                .sum::<u64>();
            assert!(reused >= row["levels"][0]["executed"].as_u64().unwrap());
        }
        let mut local: Case = serde_json::from_value(rows["cases"][2]["case"].clone())?;
        let story = fs::read(&local.story)?;
        local.budget = 5;
        let small = evaluate(&local, &story, "guided")?;
        assert_eq!(small["stop"], "goal");
        assert_eq!(small["turns"], 5);
        local.budget = 4;
        let short = evaluate(&local, &story, "guided")?;
        assert_eq!(short["stop"], "budget");
        assert_eq!(short["executed"], 4);
        Ok(())
    }

    #[test]
    fn same_room_histories_can_agree_or_diverge() -> Result<()> {
        let rows = report("tests/study-history.json", "guided")?;
        let diverge = &rows["cases"][0]["result"];
        let agree = &rows["cases"][1]["result"];
        assert_eq!(diverge["results"][0]["commands"], json!(["blue", "test"]));
        assert_eq!(agree["results"][0]["commands"], json!(["red", "test"]));
        assert_eq!(diverge["levels"][0]["grouped"], 1);
        assert_eq!(agree["levels"][0]["grouped"], 1);
        assert_eq!(agree["executed"], 6);
        assert_eq!(diverge["executed"], 9);
        assert_eq!(diverge["levels"][2]["fallback"], true);
        assert_eq!(diverge["levels"][2]["executed"], 0);
        assert_eq!(diverge["levels"][2]["reused"], 3);
        assert_eq!(diverge["levels"][3]["reused"], 3);
        Ok(())
    }

    #[test]
    fn fallback_never_uses_a_fatal_hit() -> Result<()> {
        let story = fs::read("target/hazard.z3")?;
        let case = Case {
            name: "death".into(),
            story: "target/hazard.z3".into(),
            seed: 1,
            goal: "**** You have died ****".into(),
            commands: vec!["rescue".into(), "risk".into()],
            depth: 2,
            budget: 6,
        };
        let row = evaluate(&case, &story, "guided")?;
        assert!(row["results"].as_array().unwrap().is_empty());
        assert_eq!(row["levels"][0]["deaths"], 1);
        assert_eq!(row["levels"][1]["fallback"], true);
        assert_eq!(row["levels"][2]["deaths"], 1);
        Ok(())
    }

    #[test]
    fn group_navigation_peers_without_losing_a_replayed_route() -> Result<()> {
        let suite = "tests/study-stories.json";
        let before = report(suite, "discovery")?;
        let after = report(suite, "guided")?;
        for (old, new) in before["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(after["cases"].as_array().unwrap())
        {
            let (old, new) = (&old["result"], &new["result"]);
            assert_eq!(new["stop"], "goal");
            assert_eq!(new["verified_length"], old["verified_length"]);
            assert!(new["executed"].as_u64() <= old["executed"].as_u64());
        }
        let house = &after["cases"][1]["result"];
        let levels = house["levels"].as_array().unwrap();
        assert!(levels.iter().any(|l| l["grouped"].as_u64().unwrap() > 0));
        assert!(house["executed"].as_u64() < before["cases"][1]["result"]["executed"].as_u64());
        for pair in levels.windows(2) {
            let count = |key: &str| pair[0][key].as_u64().unwrap();
            assert_eq!(
                pair[1]["frontier"],
                count("fresh") - count("grouped") - count("postponed")
            );
        }
        Ok(())
    }
}

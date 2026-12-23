use crate::{
    Goal, Outcome, advance, machine,
    probe::{Objective, Probe},
};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, fs};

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

fn evaluate(case: &Case, story: &[u8], policy: &str) -> Result<(Value, Option<usize>)> {
    let mut probe = Probe {
        seed: case.seed,
        depth: case.depth,
        ..Default::default()
    };
    match policy {
        "edges" | "globals" => (),
        "all" => probe.exhaustive = true,
        _ => bail!("expected edges, globals or all"),
    }
    let mut report = probe.explore(
        story,
        &[vec![]],
        &case.commands,
        Some(Objective {
            text: &case.goal,
            budget: case.budget,
            track_globals: policy == "globals",
        }),
    )?;
    let mut length = None;
    if let Some(hit) = report["results"].get(0) {
        let route: Vec<String> = serde_json::from_value(hit["commands"].clone())?;
        let mut vm = machine(story, case.seed);
        let goal = Goal::Text(case.goal.clone());
        for command in &route {
            ensure!(
                matches!(advance(&mut vm, &goal, false)?, Outcome::Next(_)),
                "unexpected replay stop"
            );
            vm.handle_input(command.clone());
        }
        ensure!(
            advance(&mut vm, &goal, false)? == Outcome::Hit,
            "goal failed replay"
        );
        length = Some(route.len());
    }
    report["policy"] = json!(policy);
    report["verified_length"] = json!(length);
    Ok((report, length))
}

pub fn run(path: &str, leader: &str, candidate: &str) -> Result<()> {
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(!cases.is_empty(), "empty suite");
    let mut names = HashSet::new();
    let mut rows = Vec::new();
    let mut gains = 0;
    let mut losses = 0;
    for case in &cases {
        ensure!(
            !case.name.is_empty()
                && names.insert(&case.name)
                && case.budget > 0
                && !case.goal.is_empty(),
            "invalid or duplicate case {}",
            case.name
        );
        let story = fs::read(&case.story)?;
        ensure!(
            story.len() >= 64 && story[0] == 3,
            "expected trusted V3 story"
        );
        eprintln!("case {}/{} {}", rows.len() + 1, cases.len(), case.name);
        let (baseline, a) = evaluate(case, &story, leader)?;
        let (trial, b) = evaluate(case, &story, candidate)?;
        let verdict = match (a, b) {
            (None, None) => "both_missed",
            (Some(x), Some(y)) if x == y => "equal",
            _ if b.is_some() && (a.is_none() || b < a) => {
                gains += 1;
                "gain"
            }
            _ => {
                losses += 1;
                "regression"
            }
        };
        rows.push(json!({"case":case,"leader":baseline,"candidate":trial,"verdict":verdict}));
    }
    println!(
        "{}",
        json!({"cases":rows,"gains":gains,"regressions":losses,"advance":gains>0 && losses==0})
    );
    Ok(())
}

use crate::{
    Generator, Goal, Mode, Outcome, Search, advance, machine,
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

pub(super) struct Work {
    pub(super) depth: usize,
    pub(super) budget: usize,
    pub(super) turns: usize,
    pub(super) executed: usize,
}

fn search(case: &Case, story: &[u8], mode: Mode) -> Result<Value> {
    use sha2::{Digest, Sha256};

    let mut vm = machine(story, case.seed);
    let Outcome::Next(start) = advance(&mut vm, &Goal::Pc(usize::MAX), false)? else {
        bail!("expected initial prompt")
    };
    let mut search = Search {
        offsets: Default::default(),
        state_limit: case.budget.saturating_add(1),
        causal: None,
        generator: Generator {
            prompt_words: Default::default(),
            actors: None,
            actions: case.commands.clone(),
            expedition: None,
            grammar: None,
        },
        relations: None,
        treasures: None,
        mode,
        workers: (0..rayon::current_num_threads().min(crate::probe::BATCH))
            .map(|_| machine(story, case.seed))
            .collect(),
        goal: Goal::Text(case.goal.clone()),
    };
    let mut work = Work {
        depth: 0,
        budget: case.budget,
        turns: 0,
        executed: 0,
    };
    let route = search.pass(
        start,
        case.depth,
        mode,
        &mut Default::default(),
        None,
        Some(&mut work),
    )?;
    let stop = if route.is_some() {
        "goal"
    } else if work.turns == case.budget {
        "budget"
    } else if work.depth == case.depth {
        "depth"
    } else {
        "frontier"
    };
    let results: Vec<_> = route
        .into_iter()
        .map(|commands| json!({"commands":commands,"hit":true}))
        .collect();
    Ok(
        json!({"story_sha256":format!("{:x}",Sha256::digest(story)),"seed":case.seed,
        "turns":work.turns,"executed":work.executed,"stop":stop,"results":results}),
    )
}

fn evaluate(case: &Case, story: &[u8], policy: &str) -> Result<Value> {
    let mut report = match policy {
        "exact" => search(case, story, Mode::Exact)?,
        "world" => search(case, story, Mode::World)?,
        "world-globals" => search(case, story, Mode::WorldGlobals)?,
        "edges" | "globals" | "all" => Probe {
            seed: case.seed,
            depth: case.depth,
            exhaustive: policy == "all",
            ..Default::default()
        }
        .explore(
            story,
            &[vec![]],
            &case.commands,
            Some(Objective {
                text: &case.goal,
                budget: case.budget,
                track_globals: policy == "globals",
            }),
        )?,
        _ => bail!("unknown evaluation policy {policy}"),
    };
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
        let (outcome, text) = crate::advance_output(&mut vm, &goal, false)?;
        ensure!(outcome == Outcome::Hit, "goal failed replay");
        report["results"][0]["output"] = json!(text);
        length = Some(route.len());
    }
    report["policy"] = json!(policy);
    report["verified_length"] = json!(length);
    Ok(report)
}

pub fn run(path: &str, policy: &str) -> Result<()> {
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
        let story = fs::read(&case.story)?;
        ensure!(
            story.len() >= 64 && story[0] == 3,
            "expected trusted V3 story"
        );
        eprintln!("case {}/{} {}", rows.len() + 1, cases.len(), case.name);
        let result = evaluate(case, &story, policy)?;
        rows.push(json!({"case":case,"result":result}));
    }
    println!("{}", json!({"cases":rows}));
    Ok(())
}

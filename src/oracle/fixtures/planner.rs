mod assistance;
use super::{Checkpoint, Fixture, predicate, replay};
use crate::{Goal, graph, oracle::Target, relations::Relations, solve_measured};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, time::Instant};

pub(super) fn prefix_digest(commands: &[String]) -> String {
    format!("{:x}", Sha256::digest(commands.join("\n")))
}

pub(super) fn validate(goals: &[Checkpoint]) -> Result<()> {
    let mut seen = HashSet::new();
    for g in goals {
        if let Some(deps) = &g.requires {
            ensure!(
                g.id.is_some() && deps.all.iter().chain(&deps.any).all(|id| seen.contains(id)),
                "unknown or forward dependency"
            );
        }
        if let Some(id) = &g.id {
            ensure!(
                g.turn > 0 && !id.is_empty() && !id.contains(',') && seen.insert(id.clone()),
                "invalid or duplicate milestone {id}"
            );
        }
    }
    Ok(())
}

pub(super) fn probe(
    story: &[u8],
    seed: u32,
    run: &super::Replay,
    goals: &[Checkpoint],
    g: &mut Checkpoint,
) -> Result<()> {
    let mut vm = super::opening(story, seed)?;
    let goal = Goal::parse(&g.goal)?;
    let relations = if let Goal::In(spec) = &goal {
        Some(Relations::parse(spec, story, &vm, run.actors)?)
    } else {
        None
    };
    let target = Target { goal, relations };
    let suffix: Vec<_> = run.commands[..g.turn].iter().map(String::as_str).collect();
    for prev in goals.iter().filter(|p| p.id.is_some() && p.turn < g.turn) {
        let id = prev.id.as_ref().unwrap();
        let start = run.observations[prev.turn - 1]
            .state
            .as_ref()
            .context("missing predecessor prompt")?;
        let (drop, wait, swap) = target.interventions(&mut vm, start, &suffix[prev.turn - 1..])?;
        if !drop {
            g.deletion_losses.push(id.clone());
        }
        if !wait {
            g.wait_losses.push(id.clone());
        }
        if swap == Some(false) {
            g.swap_losses.push(id.clone());
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    story: String,
    seed: u32,
    goal: String,
    depth: usize,
    budget: usize,
    generator: String,
    kind: String,
    fixture: String,
    target: String,
    #[serde(default)]
    setup: Vec<String>,
}

pub(super) fn flags(generator: &str, policy: &str, states: usize) -> Vec<String> {
    vec![
        "--graph".into(),
        "--frotz".into(),
        format!("--states={}", states),
        format!("--{}", generator),
        format!("--{policy}"),
    ]
}

impl Case {
    fn search(
        &self,
        story: &[u8],
        start: crate::State,
        policy: &str,
        goal: &str,
        (depth, states): (usize, usize),
        work: &mut graph::Work,
    ) -> Result<Vec<String>> {
        solve_measured(
            story,
            Goal::parse(goal)?,
            depth,
            self.seed,
            flags(&self.generator, policy, states),
            Some(start),
            work,
        )
    }

    fn evaluate(&self, policy: &str) -> Result<Value> {
        let story = fs::read(&self.story)?;
        let fixture: Fixture = serde_json::from_slice(&fs::read(&self.fixture)?)?;
        ensure!(
            story.len() >= 64
                && story[0] == 3
                && fixture.version == 2
                && fixture.seed == self.seed
                && fixture.actors == (self.generator == "actors")
                && fixture.story_sha256 == format!("{:x}", Sha256::digest(&story)),
            "wrong fixture inputs"
        );
        validate(&fixture.goals)?;
        let target = fixture
            .goals
            .iter()
            .find(|g| g.id.as_ref() == Some(&self.target))
            .context("unknown milestone")?;
        let local = self.kind == "local";
        let joint = self.goal.starts_with("in=") || self.goal.starts_with("state=");
        let kind = if target.required {
            "terminal"
        } else if joint && self.goal.contains(';') {
            "joint"
        } else {
            "milestone"
        };
        ensure!(
            target.goal == self.goal
                && self.depth > 0
                && self.budget > 0
                && matches!(self.generator.as_str(), "actors" | "explore" | "zil")
                && (local || self.kind == kind)
                && local != self.setup.is_empty(),
            "invalid planning case"
        );
        let vm = super::opening(&story, self.seed)?;
        let holds = predicate(&story, &vm, &self.goal, fixture.actors)?;
        let prefix = self.setup.join("\n");
        let setup = replay(&story, self.seed, &prefix, false)?;
        ensure!(
            setup.commands == self.setup && !setup.observations.iter().any(&holds),
            "invalid or solved setup"
        );
        if local {
            let digest = prefix_digest(&self.setup);
            let predecessor = fixture
                .goals
                .iter()
                .find(|g| {
                    g.turn == self.setup.len()
                        && g.turn < target.turn
                        && g.prefix_sha256.as_ref() == Some(&digest)
                })
                .context("unverified prefix")?;
            ensure!(
                predicate(&story, &vm, &predecessor.goal, fixture.actors)?(
                    setup.observations.last().unwrap()
                ),
                "predecessor failed"
            );
        }
        let start = setup
            .observations
            .last()
            .unwrap()
            .state
            .clone()
            .context("terminal setup")?;
        let mut work = graph::Work::default();
        if assistance::POLICIES.contains(&policy) {
            ensure!(!local, "assistance requires a fresh start");
            return self.experiment(&story, &fixture, policy, setup);
        }
        let result = self.search(
            &story,
            start,
            policy,
            &self.goal,
            (self.depth, self.budget),
            &mut work,
        );
        let (stop, commands) = match result {
            Ok(route) => {
                let script = self.setup.iter().chain(&route).cloned().collect::<Vec<_>>();
                let run = replay(&story, self.seed, &script.join("\n"), false)?;
                ensure!(
                    !route.is_empty()
                        && route.len() <= self.depth
                        && run.commands == script
                        && run.observations.iter().position(&holds) == Some(script.len()),
                    "independent replay failed"
                );
                ("goal", route)
            }
            Err(error) => match error.downcast_ref::<graph::Stop>() {
                Some(graph::Stop::Depth(_)) => ("depth", vec![]),
                Some(_) => ("budget", vec![]),
                None => return Err(error),
            },
        };
        Ok(
            json!({"story_sha256":fixture.story_sha256,"seed":self.seed,"policy":policy,"stop":stop,"verified_length":(!commands.is_empty()).then_some(commands.len()),"commands":commands,"executed":work.executed,"states":work.states}),
        )
    }
}

pub(crate) fn run(path: &str, policy: &str) -> Result<()> {
    ensure!(
        matches!(
            policy,
            "symbolic" | "causal" | "subgoals" | "semantic" | "temporal"
        ) || assistance::POLICIES.contains(&policy),
        "unknown planning policy"
    );
    let suite: Vec<Value> = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(!suite.is_empty(), "empty suite");
    let start = Instant::now();
    let mut rows = Vec::new();
    let mut names = HashSet::new();
    for raw in &suite {
        let case: Case = serde_json::from_value(raw.clone())?;
        ensure!(
            !case.name.is_empty() && names.insert(case.name.clone()),
            "invalid or repeated case"
        );
        let result = case.evaluate(policy).with_context(|| case.name.clone())?;
        rows.push(json!({"case":raw,"result":result}));
        eprintln!(
            "planning {}/{} {:.2} cases/s",
            rows.len(),
            suite.len(),
            rows.len() as f64 / start.elapsed().as_secs_f64()
        );
    }
    println!("{}", json!({"cases":rows}));
    Ok(())
}

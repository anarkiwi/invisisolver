use super::super::{Replay, Requires, opening};
use super::{Case, Fixture, predicate, replay};
use crate::graph;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const POLICIES: [&str; 3] = ["autonomous", "milestones", "dependencies"];

fn frontier<'a>(
    goal: &'a str,
    rules: &BTreeMap<&'a str, Requires>,
    seen: &BTreeSet<&str>,
    ready: &mut BTreeSet<&'a str>,
    visited: &mut BTreeSet<&'a str>,
) {
    if seen.contains(goal) || !visited.insert(goal) {
        return;
    }
    let Some(rule) = rules.get(goal) else {
        ready.insert(goal);
        return;
    };
    let mut blocked = false;
    let need_any = !rule.any.iter().any(|id| seen.contains(id.as_str()));
    for dep in rule.all.iter().chain(rule.any.iter().filter(|_| need_any)) {
        if !seen.contains(dep.as_str()) {
            blocked = true;
            frontier(
                rules.get_key_value(dep.as_str()).unwrap().0,
                rules,
                seen,
                ready,
                visited,
            );
        }
    }
    if !blocked {
        ready.insert(goal);
    }
}

impl Case {
    pub(super) fn experiment(
        &self,
        story: &[u8],
        fixture: &Fixture,
        policy: &str,
        mut run: Replay,
    ) -> Result<Value> {
        let vm = opening(story, self.seed)?;
        let named: BTreeMap<_, _> = fixture
            .goals
            .iter()
            .filter_map(|g| Some((g.id.as_deref()?, g)))
            .collect();
        let mut predicates = BTreeMap::new();
        let mut rules = BTreeMap::new();
        for g in named.values() {
            ensure!(
                predicates
                    .insert(
                        g.goal.as_str(),
                        predicate(story, &vm, &g.goal, fixture.actors)?
                    )
                    .is_none(),
                "duplicate predicate"
            );
            if policy == "dependencies" {
                let mut rule = Requires::default();
                if let Some(deps) = &g.requires {
                    let resolve = |id: &String| named[id.as_str()].goal.clone();
                    rule.all.extend(deps.all.iter().map(resolve));
                    rule.any.extend(deps.any.iter().map(resolve));
                }
                rules.insert(g.goal.as_str(), rule);
            }
        }
        let goal = self.goal.as_str();
        ensure!(
            predicates.len() > 1 && named.values().all(|g| g.goal == goal || !g.required),
            "expected one target and intermediate goals"
        );
        let mut seen = BTreeSet::new();
        let mut failed = BTreeSet::new();
        let mut attempts = Vec::new();
        let (mut states, mut executed) = (0, 0);
        let mut stop = "depth";
        let mut won = false;
        loop {
            let hit = run.observations.iter().position(&predicates[goal]);
            if let Some(i) = hit {
                run.commands.truncate(i);
                run.observations.truncate(i + 1);
                won = true;
                stop = "goal";
            }
            for (&name, test) in &predicates {
                if name != goal
                    && run
                        .observations
                        .windows(2)
                        .any(|pair| !test(&pair[0]) && test(&pair[1]))
                {
                    seen.insert(name);
                }
            }
            if won
                || run.commands.len() == self.depth
                || run.observations.last().unwrap().state.is_none()
            {
                break;
            }
            if states == self.budget || executed == 1_000_000 {
                stop = "budget";
                break;
            }
            let mut ready = BTreeSet::new();
            match policy {
                "dependencies" => frontier(goal, &rules, &seen, &mut ready, &mut BTreeSet::new()),
                "milestones" => ready.extend(
                    predicates
                        .keys()
                        .copied()
                        .filter(|&p| p != goal && !seen.contains(p)),
                ),
                _ => {}
            }
            ready.retain(|&p| !predicates[p](run.observations.last().unwrap()));
            let next = ready.difference(&failed).next().copied().unwrap_or(goal);
            let start = run
                .observations
                .last()
                .unwrap()
                .state
                .clone()
                .context("missing live prompt")?;
            let mut work = graph::Work {
                execution_cap: Some(1_000_000 - executed),
                ..Default::default()
            };
            let result = self.search(
                story,
                start,
                "subgoals",
                next,
                (self.depth - run.commands.len(), self.budget - states),
                &mut work,
            );
            states += work.states;
            executed += work.executed;
            let outcome = match result {
                Ok(route) => {
                    ensure!(!route.is_empty(), "empty milestone route");
                    let offset = run.commands.len();
                    run.commands.extend(route);
                    let verified = replay(story, self.seed, &run.commands.join("\n"), false)?;
                    ensure!(
                        verified.commands == run.commands
                            && verified.commands.len() <= self.depth
                            && verified.observations[offset + 1..]
                                .iter()
                                .position(&predicates[next])
                                == Some(verified.commands.len() - offset - 1),
                        "milestone replay failed"
                    );
                    run = verified;
                    failed.clear();
                    "goal"
                }
                Err(err) => match err.downcast_ref::<graph::Stop>() {
                    Some(graph::Stop::Depth(_)) => "depth",
                    Some(_) => "budget",
                    None => return Err(err),
                },
            };
            attempts.push(
                json!({"goal":next,"stop":outcome,"states":work.states,"executed":work.executed}),
            );
            if outcome != "goal" {
                if next == goal {
                    stop = outcome;
                    break;
                }
                failed.insert(next);
            }
        }
        let (commands, prefix) = if won {
            (run.commands, vec![])
        } else {
            (vec![], run.commands)
        };
        Ok(json!({
            "story_sha256":fixture.story_sha256,"seed":self.seed,"policy":policy,"stop":stop,
            "verified_length":won.then_some(commands.len()),"commands":commands,"prefix":prefix,
            "progress":seen,"attempts":attempts,"states":states,"executed":executed
        }))
    }
}

//! Regress unsatisfied facts through grounded commands at each VM prompt.
mod ir;
use crate::{
    goal::{self, Leaf, Spec, Test, View},
    search::{Policy, Search, Work},
    vm::Vm,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    story_sha256: String,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    command: String,
    requires: Vec<String>,
    effects: Vec<String>,
}

struct Writer {
    command: usize,
    guards: Vec<Leaf>,
}

struct Index {
    commands: Vec<String>,
    writers: Vec<Writer>,
    producers: HashMap<Leaf, Vec<usize>>,
}

fn persistent(leaf: &Leaf) -> Result<()> {
    ensure!(
        !matches!(leaf, Leaf::Text(_) | Leaf::Pc(_) | Leaf::Ended),
        "expected a prompt state condition, got {leaf:?}"
    );
    Ok(())
}

impl Index {
    fn compile(vm: &Vm, model: Model) -> Result<Self> {
        ensure!(
            model.story_sha256 == vm.game.program.story().sha256(),
            "model is for another story"
        );
        let atom = |s: &String| {
            let Test::Leaf(leaf, _) = Test::atom(s, vm.game.story(), vm)? else {
                unreachable!()
            };
            persistent(&leaf)?;
            Ok(leaf)
        };
        let mut index = Self {
            commands: vec![],
            writers: vec![],
            producers: HashMap::new(),
        };
        let mut ids = HashMap::new();
        for rule in model.rules {
            ensure!(
                !rule.command.trim().is_empty() && !rule.command.contains(['\r', '\n']),
                "expected one command line"
            );
            ensure!(
                !rule.effects.is_empty(),
                "missing effects for {:?}",
                rule.command
            );
            let command = *ids.entry(rule.command.clone()).or_insert_with(|| {
                index.commands.push(rule.command);
                index.commands.len() - 1
            });
            let guards = rule.requires.iter().map(atom).collect::<Result<_>>()?;
            for effect in &rule.effects {
                index
                    .producers
                    .entry(atom(effect)?)
                    .or_default()
                    .push(index.writers.len());
            }
            index.writers.push(Writer { command, guards });
        }
        Ok(index)
    }

    /// Each edge from an effect to a missing prerequisite consumes one command.
    fn candidates(&self, vm: &Vm, roots: &[&Leaf], left: usize) -> Vec<usize> {
        let view = View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        let mut queue: VecDeque<_> = roots.iter().map(|&leaf| (leaf, left)).collect();
        let mut visited = HashSet::new();
        let mut commands = BTreeSet::new();
        while let Some((fact, remaining)) = queue.pop_front() {
            if !visited.insert(fact) || fact.holds(&view) {
                continue;
            }
            let Some(writers) = self.producers.get(fact) else {
                continue;
            };
            for &id in writers {
                let writer = &self.writers[id];
                let mut ready = true;
                for guard in &writer.guards {
                    if !guard.holds(&view) {
                        ready = false;
                        if remaining > 1 {
                            queue.push_back((guard, remaining - 1));
                        }
                    }
                }
                if ready {
                    commands.insert(writer.command);
                }
            }
        }
        commands.into_iter().collect()
    }
}

fn roots<'a>(test: &'a Test, facts: &mut Vec<&'a Leaf>) -> Result<()> {
    match test {
        Test::Leaf(leaf, _) => {
            persistent(leaf)?;
            facts.push(leaf);
        }
        Test::All(items) | Test::Any(items) => {
            for item in items {
                roots(item, facts)?;
            }
        }
        Test::Not(_) => bail!("use an explicit complementary atom for a planning goal"),
    }
    Ok(())
}

pub(crate) fn solve(
    story: &[u8],
    model: &str,
    goal: &str,
    depth: usize,
    seed: u32,
    mut budget: usize,
) -> Result<Vec<String>> {
    let spec = Spec::load(goal, story, Some(seed))?;
    let mut probe = goal::boot(story, seed)?;
    let model = ir::load(model, &mut probe, &spec)?;
    let index = Index::compile(&probe, model)?;
    goal::search_phases(
        story,
        &spec,
        depth,
        &mut vec![],
        |vm, start, test, goal, left| {
            let mut facts = vec![];
            roots(test, &mut facts)?;
            let search = Search {
                game: &vm.game,
                seed,
                goal,
                policy: Policy::Exact,
                commands: &index.commands,
                states: budget.saturating_add(1),
                budget,
            };
            let mut work = Work::default();
            let route = search.route_with(start, left, &mut work, |state, remaining| {
                probe.restore(state);
                index.candidates(&probe, &facts, remaining)
            })?;
            budget -= work.executed;
            route.context(if budget == 0 {
                "planning command budget exhausted"
            } else {
                "no route through modeled commands within depth"
            })
        },
    )
}

#[cfg(test)]
mod tests;

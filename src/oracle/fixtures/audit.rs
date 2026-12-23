use super::{opening, planner, predicate, replay};
use crate::{
    Generator, Goal, Outcome, State, Vm, graph, oracle::Target, play, relations::Relations,
    solve_measured,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{fs, time::Instant};

struct Audit<'a> {
    vm: Vm,
    generator: Generator,
    target: Target,
    commands: &'a [String],
}

impl Audit<'_> {
    fn after(&mut self, start: &State, command: &str) -> Result<Outcome> {
        Ok(self.target.check(play(
            &mut self.vm,
            start,
            command,
            &self.target.goal,
            false,
        )?))
    }

    fn preserves(&mut self, outcome: &Outcome, index: usize) -> Result<bool> {
        match outcome {
            Outcome::Hit => Ok(true),
            Outcome::End => Ok(false),
            Outcome::Next(state) => self.target.reaches(
                &mut self.vm,
                state,
                self.commands[index + 1..].iter().map(String::as_str),
            ),
        }
    }

    fn compose(&mut self, mut state: State) -> Result<Option<Vec<String>>> {
        let mut path = Vec::new();
        for index in 0..self.commands.len() {
            let mut actions = self.generator.commands(&state);
            actions.sort_by_key(|c| c != &self.commands[index]);
            let mut next = None;
            for action in actions {
                let result = self.after(&state, &action)?;
                if self.preserves(&result, index)? {
                    path.push(action);
                    if let Outcome::Next(s) = result {
                        next = Some(s);
                    } else {
                        return Ok(Some(path));
                    }
                    break;
                }
            }
            let Some(successor) = next else {
                return Ok(None);
            };
            state = successor;
        }
        Ok(None)
    }
}

pub(super) fn run(story: &[u8], args: &[String]) -> Result<()> {
    let [path, from, to, generator, seed, budget] = args else {
        anyhow::bail!("expected SOLUTION FROM TO GENERATOR SEED STATES")
    };
    let seed = seed.parse()?;
    let budget: usize = budget.parse()?;
    ensure!(
        budget > 0 && matches!(generator.as_str(), "explore" | "zil" | "actors"),
        "invalid generator or budget"
    );
    let script = fs::read_to_string(path)?;
    let run = replay(story, seed, &script, true)?;
    ensure!(run.actors == (generator == "actors"), "generator mismatch");
    planner::validate(&run.assertions)?;
    let find = |id: &String| {
        run.assertions
            .iter()
            .find(|g| g.id.as_ref() == Some(id))
            .with_context(|| format!("unknown checkpoint {id}"))
    };
    let a = find(from)?;
    let b = find(to)?;
    ensure!(a.turn < b.turn, "expected increasing checkpoint turns");
    let mut vm = opening(story, seed)?;
    let holds = predicate(story, &vm, &b.goal, run.actors)?;
    ensure!(
        predicate(story, &vm, &a.goal, run.actors)?(&run.observations[a.turn]),
        "invalid predecessor"
    );
    ensure!(
        run.observations[a.turn..=b.turn].iter().position(&holds) == Some(b.turn - a.turn),
        "target missing or already reached"
    );
    let commands = &run.commands[a.turn..b.turn];
    let prompt = |turn: usize| {
        run.observations[turn]
            .state
            .as_ref()
            .context("expected live prompt")
    };
    let start = prompt(a.turn)?;
    let mut work = graph::Work::default();
    let result = solve_measured(
        story,
        Goal::parse(&b.goal)?,
        commands.len(),
        seed,
        planner::flags(generator, "subgoals", budget),
        Some(start.clone()),
        &mut work,
    );
    let (stop, route) = match result {
        Ok(path) => ("goal", Some(path)),
        Err(error) => match error.downcast_ref::<graph::Stop>() {
            Some(graph::Stop::Depth(_)) => ("depth", None),
            Some(_) => ("budget", None),
            None => return Err(error),
        },
    };
    let goal = Goal::parse(&b.goal)?;
    let relations = if let Goal::In(spec) = &goal {
        Some(Relations::parse(spec, story, &vm, run.actors)?)
    } else {
        None
    };
    vm.resume_prompt(start);
    let vocabulary = Generator::from_story(story, &vm, Some(&format!("--{generator}")))?;
    let mut audit = Audit {
        vm,
        generator: vocabulary,
        target: Target { goal, relations },
        commands,
    };
    let mut steps = Vec::new();
    let begin = Instant::now();
    for (index, reference) in commands.iter().enumerate() {
        let turn = a.turn + index;
        let state = prompt(turn)?;
        let actions = audit.generator.commands(state);
        let mut immediate = 0;
        let mut substitutes = 0;
        for action in &actions {
            let result = audit.after(state, action)?;
            immediate += usize::from(matches!(result, Outcome::Hit));
            substitutes += usize::from(audit.preserves(&result, index)?);
        }
        steps.push(json!({"turn":turn+1,"generated":actions.len(),"literal":actions.contains(reference),"immediate":immediate,"preserving":substitutes}));
        eprintln!(
            "audit {}/{} {:.1} steps/s",
            index + 1,
            commands.len(),
            (index + 1) as f64 / begin.elapsed().as_secs_f64()
        );
    }
    let composed = audit.compose(start.clone())?;
    for path in [route.as_ref(), composed.as_ref()].into_iter().flatten() {
        let mut inputs = run.commands[..a.turn].to_vec();
        inputs.extend_from_slice(path);
        let verified = replay(story, seed, &inputs.join("\n"), false)?;
        ensure!(
            verified.commands == inputs
                && path.len() <= commands.len()
                && verified.observations[a.turn..].iter().position(&holds) == Some(path.len()),
            "transition replay failed"
        );
        for (i, cmd) in path.iter().enumerate() {
            let state = verified.observations[a.turn + i]
                .state
                .as_ref()
                .context("missing prompt")?;
            ensure!(
                audit.generator.commands(state).contains(cmd),
                "action outside generator"
            );
        }
    }
    println!(
        "{}",
        json!({
            "from":from,"to":to,"generator":generator,"seed":seed,"budget":budget,"depth":commands.len(),
            "planner":{"stop":stop,"length":route.map(|p|p.len()),"states":work.states,"executed":work.executed},
            "composed_length":composed.map(|p|p.len()),"steps":steps
        })
    );
    Ok(())
}

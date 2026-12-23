mod audit;
pub(crate) mod planner;
use crate::{Goal, Outcome, State, Vm, World, advance_output, machine, relations::Relations};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
};

#[derive(Deserialize, Serialize)]
struct Fixture {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    actors: bool,
    version: u32,
    story_sha256: String,
    seed: u32,
    goals: Vec<Checkpoint>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Requires {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    all: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    any: Vec<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct Checkpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requires: Option<Requires>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prefix_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deletion_losses: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    wait_losses: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    swap_losses: Vec<String>,
    turn: usize,
    goal: String,
    required: bool,
}

struct Observation {
    state: Option<State>,
    room: String,
    text: String,
}

pub(crate) fn capture(output: &str, pattern: &str) -> Result<String> {
    let (length, pattern) = pattern
        .split_once(' ')
        .context("expected length and pattern")?;
    let length: usize = length.parse()?;
    let (prefix, suffix) = pattern.split_once("{}").context("missing {}")?;
    ensure!(
        length > 0 && !prefix.is_empty() && !suffix.contains("{}"),
        "invalid capture"
    );
    let mut hits = output.match_indices(prefix).filter_map(|(i, _)| {
        let rest = &output[i + prefix.len()..];
        let value = rest.get(..length)?;
        (rest[length..].starts_with(suffix) && value.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then_some(value)
    });
    let value = hits.next().context("capture not found")?;
    ensure!(hits.next().is_none(), "ambiguous capture");
    Ok(value.to_ascii_lowercase())
}

pub(crate) fn render(mut line: &str, vars: &HashMap<&str, String>) -> Result<String> {
    let mut result = String::new();
    while let Some((before, rest)) = line.split_once("${") {
        result.push_str(before);
        let (key, after) = rest.split_once('}').context("unterminated variable")?;
        let mut parts = key.split(':');
        let name = parts.next().unwrap();
        let value = vars
            .get(name)
            .with_context(|| format!("undefined variable {name}"))?;
        result.push_str(if let Some(start) = parts.next() {
            let end = parts.next().context("missing range end")?;
            ensure!(parts.next().is_none(), "invalid range");
            value
                .get(start.parse::<usize>()?..end.parse::<usize>()?)
                .context("invalid range")?
        } else {
            value
        });
        line = after;
    }
    result.push_str(line);
    Ok(result)
}

#[derive(Default)]
struct Replay {
    actors: bool,
    commands: Vec<String>,
    observations: Vec<Observation>,
    assertions: Vec<Checkpoint>,
}

fn replay(story: &[u8], seed: u32, script: &str, compile: bool) -> Result<Replay> {
    let mut vm = machine(story, seed);
    crate::frotz::configure(&mut vm, seed);
    let mut run = Replay::default();
    let mut vars = HashMap::new();
    let mut output = String::new();
    for line in std::iter::once("").chain(
        script
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#')),
    ) {
        if compile && line == "@actors" {
            ensure!(
                run.commands.is_empty() && !run.actors,
                "place @actors at start"
            );
            run.actors = true;
            continue;
        }
        if compile && let Some(spec) = line.strip_prefix("@capture ") {
            let (name, pattern) = spec.split_once(' ').context("missing pattern")?;
            ensure!(
                !name.is_empty() && !vars.contains_key(name),
                "invalid or repeated variable"
            );
            vars.insert(
                name,
                capture(&output, pattern).with_context(|| format!("capture {name}"))?,
            );
            continue;
        }
        if compile && (line.starts_with("@milestone ") || line.starts_with("@terminal ")) {
            let mut words = line.splitn(3, ' ');
            let required = words.next() == Some("@terminal");
            let id = words.next().unwrap();
            let mut goal = words.next().context("missing milestone predicate")?;
            let mut requires = Requires::default();
            while let Some((word, rest)) = goal.split_once(' ') {
                if let Some(ids) = word.strip_prefix("all=") {
                    requires.all.extend(ids.split(',').map(String::from));
                } else if let Some(ids) = word.strip_prefix("any=") {
                    requires.any.extend(ids.split(',').map(String::from));
                } else {
                    break;
                }
                goal = rest;
            }
            let deps = !requires.all.is_empty() || !requires.any.is_empty();
            run.assertions.push(Checkpoint {
                turn: run.commands.len(),
                goal: goal.into(),
                required,
                id: Some(id.into()),
                requires: deps.then_some(requires),
                prefix_sha256: Some(planner::prefix_digest(&run.commands)),
                ..Default::default()
            });
            continue;
        }
        if compile && let Some(goal) = line.strip_prefix("@goal ") {
            run.assertions.push(Checkpoint {
                turn: run.commands.len(),
                goal: goal.into(),
                required: true,
                ..Default::default()
            });
            continue;
        }
        if let Some(last) = run.observations.last() {
            ensure!(!compile || !line.starts_with('@'), "unknown directive");
            let cmd = if compile {
                render(line, &vars)?
            } else {
                line.into()
            };
            vm.resume_prompt(last.state.as_ref().context("command after end of story")?);
            vm.handle_input(cmd.clone());
            run.commands.push(cmd);
        }
        let (outcome, text) = advance_output(&mut vm, &Goal::Pc(usize::MAX), false)?;
        output.push_str(&text);
        output.push('\n');
        let (state, room) = if let Outcome::Next(s) = outcome {
            (Some(s), vm.get_current_room().1)
        } else {
            (None, String::new())
        };
        run.observations.push(Observation { state, room, text });
    }
    ensure!(!compile || !run.commands.is_empty(), "empty solution");
    Ok(run)
}

fn opening(story: &[u8], seed: u32) -> Result<Vm> {
    let mut vm = machine(story, seed);
    crate::frotz::configure(&mut vm, seed);
    ensure!(
        matches!(
            crate::advance(&mut vm, &Goal::Pc(usize::MAX), false)?,
            Outcome::Next(_)
        ),
        "expected opening prompt"
    );
    Ok(vm)
}

fn predicate(
    story: &[u8],
    vm: &Vm,
    spec: &str,
    actors: bool,
) -> Result<impl Fn(&Observation) -> bool + use<>> {
    let goal = Goal::parse(spec)?;
    let relations = match &goal {
        Goal::In(s) => Some(Relations::parse(s, story, vm, actors)?),
        Goal::Room(s) if !s.is_empty() => None,
        Goal::Text(_) => None,
        _ => bail!("expected state, room or text goal"),
    };
    Ok(move |obs: &Observation| match &goal {
        Goal::Room(s) => obs.room == *s,
        Goal::Text(s) => obs.text.contains(s),
        _ => obs
            .state
            .as_ref()
            .is_some_and(|s| relations.as_ref().unwrap().satisfied(&s.memory)),
    })
}

fn discover(story: &[u8], vm: &Vm, run: &Replay) -> Result<Vec<Checkpoint>> {
    let mut goals = Vec::new();
    let mut seen = HashSet::new();
    for (i, pair) in run.observations.windows(2).enumerate() {
        let (Some(a), Some(b)) = (&pair[0].state, &pair[1].state) else {
            continue;
        };
        let mut record = |goal: String| {
            if seen.insert(goal.clone()) {
                goals.push(Checkpoint {
                    goal,
                    turn: i + 1,
                    required: false,
                    ..Default::default()
                });
            }
        };
        if pair[0].room != pair[1].room && !pair[1].room.is_empty() {
            record(format!("room={}", pair[1].room));
        }
        let before = World::read(&a.memory)?.objects.as_chunks::<9>().0;
        let after = World::read(&b.memory)?.objects.as_chunks::<9>().0;
        for (j, (old, new)) in before.iter().zip(after).enumerate() {
            if old[4] == new[4] || new[4] == 0 {
                continue;
            }
            let child = (j + 1) as u8;
            let spec = format!(
                "{}:{}",
                vm.get_object_name(child.into()),
                vm.get_object_name(new[4].into())
            );
            if let Ok(r) = Relations::parse(&spec, story, vm, run.actors)
                && r.targets == [(child, new[4])]
            {
                record(format!("in={spec}"));
            }
        }
    }
    Ok(goals)
}

pub fn run(story: &[u8], flag: &str, args: &[String]) -> Result<()> {
    ensure!(
        story.len() >= 64 && story[0] == 3,
        "expected trusted V3 story"
    );
    let story_sha256 = format!("{:x}", Sha256::digest(story));
    if flag == "--audit-transition" {
        return audit::run(story, args);
    }
    if flag == "--check-goals" {
        let [path, candidate] = args else {
            bail!("expected FIXTURE COMMANDS")
        };
        let fixture: Fixture = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            matches!(fixture.version, 1 | 2) && fixture.story_sha256 == story_sha256,
            "fixture version or story mismatch"
        );
        ensure!(
            fixture.goals.iter().any(|g| g.required),
            "fixture has no required goals"
        );
        planner::validate(&fixture.goals)?;
        let run = replay(story, fixture.seed, &fs::read_to_string(candidate)?, false)?;
        let vm = opening(story, fixture.seed)?;
        let mut passed = true;
        let mut hits = Vec::new();
        for g in fixture.goals {
            let matches = predicate(story, &vm, &g.goal, fixture.actors)?;
            let turn = run
                .observations
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, o)| matches(o))
                .map(|(i, _)| i);
            passed &= !g.required || turn.is_some();
            hits.push(json!({"goal":g.goal,"required":g.required,"turn":turn}));
        }
        println!("{}", json!({"passed":passed,"hits":hits}));
        ensure!(passed, "missing required goal");
        return Ok(());
    }
    let [path, rest @ ..] = args else {
        bail!("expected SOLUTION [SEED [COMMANDS]]")
    };
    ensure!(rest.len() <= 2, "expected SOLUTION [SEED [COMMANDS]]");
    let seed = rest.first().map_or(Ok(1), |s| s.parse())?;
    let vm = opening(story, seed)?;
    let mut run = replay(story, seed, &fs::read_to_string(path)?, true)?;
    let mut goals = discover(story, &vm, &run)?;
    planner::validate(&run.assertions)?;
    let version = if run.assertions.iter().any(|g| g.id.is_some()) {
        2
    } else {
        1
    };
    for mut g in std::mem::take(&mut run.assertions) {
        ensure!(
            g.turn > 0 && predicate(story, &vm, &g.goal, run.actors)?(&run.observations[g.turn]),
            "unmet goal at turn {}: {}",
            g.turn,
            g.goal
        );
        if g.id.is_some() {
            planner::probe(story, seed, &run, &goals, &mut g)?;
        }
        goals.retain(|other| other.goal != g.goal || other.id.is_some());
        goals.push(g);
    }
    ensure!(!goals.is_empty(), "no observable goals");
    goals.sort_by_key(|g| g.turn);
    if let Some(path) = rest.get(1) {
        fs::write(path, run.commands.join("\n") + "\n")?;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&Fixture {
            actors: run.actors,
            version,
            story_sha256,
            seed,
            goals
        })?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_variables() -> Result<()> {
        let pattern = "6 Read {}.";
        let value = capture("Read ABC123.", pattern)?;
        let vars = HashMap::from([("x", value)]);
        assert_eq!(
            render("type ${x:3:6} ${x:0:3} ${x}", &vars)?,
            "type 123 abc abc123"
        );
        for bad in [
            "Read ABC123. Read XYZ321.",
            "Read ABC12.",
            "Read ABC123!",
            "Read AB!123.",
        ] {
            assert!(capture(bad, pattern).is_err());
        }
        for bad in ["${x:0:7}", "${x:2:1}", "${x:1}", "${x", "${y}"] {
            assert!(render(bad, &vars).is_err());
        }
        Ok(())
    }
}

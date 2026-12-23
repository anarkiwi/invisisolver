pub(crate) mod fixtures;
mod fuzz;
mod navigation;
mod ordering;
pub(crate) mod refine;
mod regress;
pub(crate) use regress::{discover, relocate};
mod selection;
use crate::{Goal, Outcome, State, Vm, World, advance, machine, play, relations::Relations};
use anyhow::{Result, bail, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

struct Target {
    goal: Goal,
    relations: Option<Relations>,
}

impl Target {
    fn check(&self, outcome: Outcome) -> Outcome {
        if let Outcome::Next(s) = &outcome
            && self
                .relations
                .as_ref()
                .is_some_and(|r| r.satisfied(&s.memory))
        {
            return Outcome::Hit;
        }
        outcome
    }
    fn interventions(
        &self,
        vm: &mut Vm,
        start: &State,
        suffix: &[&str],
    ) -> Result<(bool, bool, Option<bool>)> {
        let drop = self.reaches(vm, start, suffix[1..].iter().copied())?;
        let wait = suffix[0] == "wait"
            || self.reaches(
                vm,
                start,
                std::iter::once("wait").chain(suffix[1..].iter().copied()),
            )?;
        let swap = if suffix.len() > 1 && suffix[0] != suffix[1] {
            Some(
                self.reaches(
                    vm,
                    start,
                    [suffix[1], suffix[0]]
                        .into_iter()
                        .chain(suffix[2..].iter().copied()),
                )?,
            )
        } else {
            None
        };
        Ok((drop, wait, swap))
    }

    fn reaches<'a>(
        &self,
        vm: &mut Vm,
        start: &State,
        actions: impl IntoIterator<Item = &'a str>,
    ) -> Result<bool> {
        let mut state = start.clone();
        for cmd in actions {
            match self.check(play(vm, &state, cmd, &self.goal, false)?) {
                Outcome::Hit => return Ok(true),
                Outcome::End => return Ok(false),
                Outcome::Next(s) => state = s,
            }
        }
        Ok(false)
    }
}

pub enum Mode<'a> {
    Oracle,
    Refine(&'a str),
    Fuzz,
    Navigate,
    Order,
    Execute,
    LearnActions,
    Regress,
    Select(String),
}

pub fn saved_seed(script: &str) -> Result<u32> {
    let data: Value = serde_json::from_str(script)?;
    Ok(match data.get("seed") {
        Some(value) => serde_json::from_value(value.clone())?,
        None => 1,
    })
}

pub fn report(story: &[u8], spec: &str, script: &str, seed: u32, mode: Mode) -> Result<Value> {
    let fresh = || {
        let mut v = machine(story, seed);
        crate::frotz::configure(&mut v, seed);
        v
    };
    let mut vm = fresh();
    let goal = Goal::parse(spec)?;
    let relations = match &goal {
        Goal::In(s) => Some(Relations::parse(
            s,
            story,
            &vm,
            matches!(mode, Mode::Regress | Mode::LearnActions),
        )?),
        Goal::Deposit(_) => bail!("use an explicit containment goal"),
        _ => None,
    };
    let target = Target { goal, relations };
    if matches!(mode, Mode::Regress) {
        return regress::solve(story, &target, spec, script, seed, &mut vm);
    }
    if matches!(mode, Mode::Execute) {
        return selection::execute(story, &target, script, seed, &mut vm);
    }
    let commands: Vec<_> = script
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let n = commands.len();
    ensure!(n > 0, "empty walkthrough");
    let mut outcome = advance(&mut vm, &target.goal, false)?;
    let mut states = Vec::new();
    let mut groups = HashMap::new();
    let mut classes: Vec<Vec<usize>> = Vec::new();
    let mut rooms = HashSet::new();
    let mut ids = Vec::new();
    for (i, cmd) in commands.iter().enumerate() {
        let Outcome::Next(s) = target.check(outcome) else {
            bail!("trace ended or hit goal before command {}", i + 1)
        };
        let w = World::read(&s.memory)?;
        rooms.insert(w.room);
        let id = *groups
            .entry((w.room, w.objects.to_owned()))
            .or_insert_with(|| {
                classes.push(Vec::new());
                classes.len() - 1
            });
        classes[id].push(i);
        ids.push(id);
        outcome = play(&mut vm, &s, cmd, &target.goal, false)?;
        states.push(s);
    }
    ensure!(
        target.check(outcome) == Outcome::Hit,
        "walkthrough missed goal"
    );
    if matches!(mode, Mode::LearnActions) {
        return regress::learn(story, &target, spec, &states, &commands, seed, fresh);
    }
    if let Mode::Select(pool) = mode {
        return selection::learn(story, &target, &states, &commands, seed, fresh, &pool);
    }
    if matches!(mode, Mode::Order) {
        return ordering::report(story, &target, &states, &commands, seed, fresh);
    }
    if matches!(mode, Mode::Navigate) {
        return navigation::report(story, &target, &states, &commands, seed, fresh);
    }
    if matches!(mode, Mode::Fuzz) {
        return fuzz::report(&target, &states, &commands, seed, fresh);
    }
    let start = Instant::now();
    let count = AtomicUsize::new(0);
    let rows = (0..n)
        .into_par_iter()
        .map_init(fresh, |v, i| -> Result<_> {
            let (drop, wait, swap) = target.interventions(v, &states[i], &commands[i..])?;
            let mut suffixes = Vec::new();
            for &j in &classes[ids[i]] {
                if j == i
                    || (if j == i + 1 {
                        drop
                    } else {
                        target.reaches(v, &states[i], commands[j..].iter().copied())?
                    })
                {
                    suffixes.push(j + 1)
                }
            }
            let done = count.fetch_add(1, Ordering::Relaxed) + 1;
            if done == n || done.is_power_of_two() {
                eprintln!(
                    "oracle {done}/{n} {:.1} prompts/s",
                    done as f64 / start.elapsed().as_secs_f64()
                )
            }
            Ok((drop, wait, swap, suffixes))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut signatures = HashMap::new();
    let mut split = HashSet::new();
    let mut details = Vec::new();
    for (i, (drop, wait, swap, suffixes)) in rows.iter().enumerate() {
        let id = ids[i];
        let next = signatures.len();
        let sig = *signatures.entry((id, suffixes)).or_insert(next);
        if suffixes.len() != classes[id].len() {
            split.insert(id);
        }
        details.push(json!({
            "step": i+1, "world": id, "signature": sig,
            "delete": drop, "wait": wait, "swap_next": swap,
            "successful_suffixes": suffixes
        }));
    }
    let mut report = json!({
        "seed": seed, "commands": n, "rooms": rooms.len(),
        "worlds": classes.len(), "split_worlds": split.len(), "refined": signatures.len(),
        "deletable": rows.iter().filter(|r|r.0).count(),
        "wait_only": rows.iter().filter(|r|!r.0 && r.1).count(),
        "distinct_pairs": rows.iter().filter(|r|r.2.is_some()).count(),
        "swappable": rows.iter().filter(|r|r.2==Some(true)).count(),
        "steps": details
    });
    if let Mode::Refine(action) = mode {
        let data = refine::Data {
            states,
            commands: &commands,
            classes,
            labels: rows.into_iter().map(|r| r.3).collect(),
        };
        report["refinement"] = data.fit(&target, fresh, action)?;
        report["story"] = json!(refine::identity(story));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoded_dictionary() -> Result<()> {
        let s = std::fs::read("target/suspended.z3")?;
        let v = report(
            &s,
            "cannot detect any four-inch cable",
            "sensa,examine four-inch cable",
            1,
            Mode::Oracle,
        )?;
        assert_eq!(v["commands"], 1);
        Ok(())
    }
    #[test]
    fn switches_and_timer() -> Result<()> {
        let story = std::fs::read("target/timed.z3")?;
        let script = "red\nblue\nwait\nwait\nopen\nleft";
        let report = report(&story, "VICTORY", script, 1, Mode::Refine("look"))?;
        let test = &report["refinement"]["holdout"];
        assert_eq!(test["wrong"], 0);
        assert_eq!(test["matched"], 5);
        assert_eq!(test["terminal"], 1);
        let file = tempfile::NamedTempFile::new_in("target")?;
        std::fs::write(file.path(), serde_json::to_vec(&report)?)?;
        let mut commands = vec![format!("--world={}", file.path().display())];
        commands.extend(["--frotz", "blue", "red", "wait", "open", "left"].map(String::from));
        let path = crate::solve(&story, Goal::parse("VICTORY")?, 6, 1, commands)?;
        assert_eq!(path, ["blue", "red", "wait", "wait", "open", "left"]);
        Ok(())
    }
    #[test]
    fn hidden_clock() -> Result<()> {
        let s = std::fs::read("target/counter.z3")?;
        let commands = "tick\ntock\n".repeat(4);
        let v = report(&s, "Expired", &commands, 1, Mode::Refine("look"))?;
        assert_eq!(v["worlds"], 1);
        let bytes = serde_json::to_vec(&v)?;
        let projection = refine::load(&s, &bytes)?;
        assert_eq!(
            projection.values().next().unwrap(),
            &[machine(&s, 1).globals_base() + 7]
        );
        let mut wrong = s.clone();
        wrong[2] ^= 1;
        assert!(refine::load(&wrong, &bytes).is_err());
        let file = tempfile::NamedTempFile::new_in("target")?;
        std::fs::write(file.path(), bytes)?;
        let run = |mode: String| {
            crate::solve(&s, Goal::parse("Expired")?, 8, 1, vec![mode, "wait".into()])
        };
        assert!(run("--world".into()).is_err());
        assert_eq!(
            run(format!("--world={}", file.path().display()))?,
            vec!["wait"; 8]
        );
        assert_eq!(v["refinement"]["holdout"]["wrong"], 0);
        assert_eq!(v["refinement"]["holdout"]["predictions"], 56);
        assert_eq!(v["refined"], 8);
        assert_eq!(v["deletable"], 0);
        assert_eq!(v["swappable"], 7);
        assert_eq!(v["wait_only"], 8);
        assert_eq!(v["steps"][1]["successful_suffixes"], json!([1, 2]));
        for bad in ["", "tick", &"tick\n".repeat(9)] {
            assert!(report(&s, "Expired", bad, 1, Mode::Oracle).is_err());
        }
        Ok(())
    }
}

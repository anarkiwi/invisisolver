//! Compare replayed inputs against suggestions at the preceding prompt.
use super::schedule::Scheduler;
use super::*;
use anyhow::Context;
use serde::Deserialize;

#[derive(Deserialize)]
struct Recording {
    seed: u32,
    inputs: Vec<Value>,
}

pub(super) fn atom(leaf: &Leaf) -> String {
    use goal::Compare::*;
    let op = |c| match c {
        Eq => "=",
        Ne => "!=",
        Lt => "<",
        Le => "<=",
        Gt => ">",
        Ge => ">=",
    };
    match leaf {
        Leaf::Parent(o, 0) => format!("out=#{o}"),
        Leaf::Parent(o, p) => format!("in=#{o}:#{p}"),
        Leaf::Global(s, c, n) => format!("global:{s}{}{n}", op(*c)),
        Leaf::Property(o, p, c, n) => format!("property:#{o}:{p}{}{n}", op(*c)),
        Leaf::Flag(o, b, set) => format!("{}=#{o},{b}", if *set { "set" } else { "clear" }),
        Leaf::Here(o) => format!("here=#{o}"),
        Leaf::Room(r) => format!("room={r}"),
        Leaf::Prompt(pc) => format!("prompt={pc:x}"),
        Leaf::Clock(c, n) => format!("time{}{}:{:02}", op(*c), n / 60, n % 60),
        _ => unreachable!("observations cannot be scaffold targets"),
    }
}

fn matches(input: &Value, candidates: &[&str]) -> bool {
    input.as_str().is_some_and(|s| {
        candidates
            .iter()
            .any(|cmd| cmd.eq_ignore_ascii_case(s.trim()))
    })
}

#[derive(Default)]
struct Advice<'a> {
    jobs: BTreeMap<Job, Vec<&'a str>>,
    commands: Vec<&'a str>,
    conflicts: Vec<Value>,
    threats: Vec<Value>,
}

impl<'a> Advice<'a> {
    fn new(
        scheduler: &Scheduler<'a>,
        history: &History,
        view: &View,
        left: usize,
        n: usize,
        input: &Value,
    ) -> Self {
        if history.failure.is_some()
            || view.ended
            || view.vm.asks_key()
            || goal::death_banner(view.text)
        {
            return Self::default();
        }
        let Some(ready) = Goals::jobs(scheduler.monitor, history) else {
            return Self::default();
        };
        let index = scheduler.index;
        let mut commands: BTreeSet<_> = index.preparations(view.vm, left).into_iter().collect();
        let names = |i: usize| index.commands[i].as_str();
        let last = input.as_str().and_then(|s| {
            index
                .commands
                .iter()
                .position(|c| c.eq_ignore_ascii_case(s.trim()))
        });
        let missed = last.and_then(|id| index.world.missed_pickup(view.vm.memory(), id));
        let schedule = scheduler.rank(view, history, &ready, left, n, missed);
        let model = scheduler.monitor.model;
        let name = |job: Job| match job {
            Job::Step(i) => model.milestones[i].id.as_str(),
            Job::Response(i) => model.rules[i].id.as_str(),
            Job::Win => "win",
        };
        let conflicts = schedule
            .conflicts
            .iter()
            .map(|(job, other, fact)| {
                json!({
                    "goal":name(*job),"prefer_first":name(*other),"fact":atom(fact)
                })
            })
            .collect();
        let threats = schedule
            .threats
            .iter()
            .map(|(&id, facts)| {
                json!({
                    "command":names(id),"threatens":facts.iter().map(atom).collect::<Vec<_>>()
                })
            })
            .collect();
        let jobs = schedule
            .jobs
            .into_iter()
            .map(|(job, ids)| {
                commands.extend(&ids);
                (job, ids.into_iter().map(names).collect())
            })
            .collect();
        Self {
            jobs,
            conflicts,
            threats,
            commands: commands.into_iter().map(names).collect(),
        }
    }

    fn transition(&self, i: usize, (facts, via): Target, input: &Value, ready: bool) -> Value {
        let candidates = self.jobs.get(&Job::Step(i));
        let selected = candidates.is_some();
        let candidates = candidates.map_or(&[][..], Vec::as_slice);
        let suggested = matches(input, candidates);
        let gap = if !ready {
            Some("not_ready")
        } else if facts.is_empty() && candidates.is_empty() {
            Some("no_direct_target")
        } else if !selected {
            Some("not_selected")
        } else if candidates.is_empty() {
            Some("no_candidates")
        } else if !suggested {
            Some("not_suggested")
        } else {
            None
        };
        json!({"input":input,"ready":ready,"target":facts.iter().map(atom).collect::<Vec<_>>(),
            "via":via.map(atom),"candidates":candidates,"suggested":suggested,"gap":gap})
    }
}

// Branches share the exact pre-input snapshot, including the RNG and pending read.
fn confirms<'a>(
    vm: &mut Vm,
    state: &State,
    monitor: &Monitor<'a>,
    prior: &History<'a>,
    command: &str,
    completed: &[&str],
    n: usize,
) -> bool {
    vm.restore(state);
    let Ok(turn) = vm.line(command).and_then(|_| vm.run(&monitor.watch)) else {
        return false;
    };
    if goal::death_banner(&turn.text) {
        return false;
    }
    let view = View {
        vm,
        text: &turn.text,
        visited: &turn.visited,
        ended: turn.ended,
    };
    let mut branch = prior.clone();
    monitor.observe(&mut branch, &view, n, None);
    branch.failure.is_none()
        && completed.iter().all(|id| branch.current(id))
        && Goals::jobs(monitor, &branch).is_some()
}

pub(crate) fn explain(story: &[u8], model: &str, oracle: &str, run: &str) -> Result<Value> {
    let Recording { seed, inputs } = serde_json::from_str(run)?;
    let oracle: Model = serde_json::from_str(oracle)?;
    let mut vm = goal::boot(story, seed)?;
    let (monitor, mut h) = Monitor::new(&oracle, &vm)?;
    let goals = Goals::compile(&monitor, &h);
    let (index, _) = goals.ground(
        serde_json::from_str(model)?,
        &vm,
        &monitor,
        seed,
        true,
        None,
    )?;
    let scheduler = Scheduler::new(&monitor, &goals, &index);
    let mut probe = Vm::new(&vm.game, seed);
    let mut execution = super::super::machine::Log::new();
    let mut milestones = oracle
        .milestones
        .iter()
        .map(|s| json!({"id":s.id}))
        .collect::<Vec<_>>();
    let mut eligible = vec![None; milestones.len()];
    let mut previous = Advice::default();
    let mut steps = vec![];
    let mut missed = vec![];
    let mut route_gaps = vec![];
    let mut suggested = 0;
    let mut routes = 0;
    let mut transitions = 0;
    let mut alternatives = 0;
    let mut literal = 0;
    let mut checks = 0;
    let mut shared = 0;
    let mut passed = false;
    let total = inputs.len();
    let started = Instant::now();
    for (n, input) in std::iter::once(&Value::Null).chain(&inputs).enumerate() {
        let state = (!previous.commands.is_empty()).then(|| vm.state());
        let prior = h.clone();
        if n > 0 {
            serde_json::from_value::<Action>(input.clone())?
                .give(&mut vm)
                .with_context(|| format!("input {n}"))?;
        }
        let turn = vm
            .run(&monitor.watch)
            .with_context(|| format!("turn {n}"))?;
        let view = View {
            vm: &vm,
            text: &turn.text,
            visited: &turn.visited,
            ended: turn.ended,
        };
        monitor.observe(&mut h, &view, n, Some(&mut execution));
        let completed: Vec<_> = h
            .times
            .iter()
            .filter_map(|(&id, &at)| {
                (at == n || (prior.live_missing.contains(id) && h.current(id))).then_some(id)
            })
            .collect();
        let simultaneous: BTreeSet<_> = oracle
            .milestones
            .iter()
            .enumerate()
            .filter(|(_, m)| completed.contains(&m.id.as_str()))
            .flat_map(|(i, _)| {
                previous
                    .jobs
                    .get(&Job::Step(i))
                    .into_iter()
                    .flatten()
                    .copied()
            })
            .collect();
        let mut premature = vec![];
        for (i, s) in oracle.milestones.iter().enumerate() {
            let id = s.id.as_str();
            if eligible[i].is_none() && s.eligible(&h.times, n) {
                eligible[i] = Some(n);
            }
            let restored = prior.live_missing.contains(id) && h.current(id);
            let met = h.times.get(id) == Some(&n) || restored;
            let early = oracle.version == 2 && !s.rising && h.early.get(id) == Some(&n);
            if !met && !early {
                continue;
            }
            if early {
                premature.push(id);
            }
            if n == 0 {
                continue;
            }
            let ready = s.after.as_ref().is_none_or(|g| g.met(&h.times, n));
            let job = Job::Step(i);
            let target = scheduler.goals.target(job, scheduler.monitor, &prior);
            let mut detail = previous.transition(i, target, input, ready);
            if !restored && s.before.is_some() {
                detail["prepared"] = json!(prior.prepared[i]);
            }
            detail["id"] = json!(id);
            detail["at"] = json!(n);
            if !restored
                && let Some(log) = execution.get(id)
                && let Some(state) = log
                    .iter()
                    .rev()
                    .find(|entry| entry["at"].as_u64().is_some_and(|t| t < n as u64))
            {
                detail["state"] = state["state"].clone();
            }
            if early {
                detail["gap"] = json!(if prior.prepared[i] { "early" } else { "before" });
            }
            transitions += 1;
            let hit = detail["suggested"] == true;
            literal += usize::from(hit);
            let own = previous.jobs.get(&job).map_or(&[][..], Vec::as_slice);
            let valid = !early
                && h.failure.is_none()
                && !goal::death_banner(view.text)
                && Goals::jobs(&monitor, &h).is_some();
            let coverage = if hit && valid {
                "literal"
            } else if valid && simultaneous.iter().any(|cmd| matches(input, &[cmd])) {
                shared += 1;
                detail["gap"] = Value::Null;
                "shared"
            } else if !early
                && let Some(snapshot) = &state
                && let Some(command) = own
                    .iter()
                    .copied()
                    .chain(simultaneous.iter().copied().filter(|c| !own.contains(c)))
                    .find(|&cmd| {
                        if matches(input, &[cmd]) {
                            return false;
                        }
                        checks += 1;
                        confirms(&mut probe, snapshot, &monitor, &prior, cmd, &completed, n)
                    })
            {
                detail["alternative"] = json!(command);
                detail["gap"] = Value::Null;
                if own.contains(&command) {
                    alternatives += 1;
                    "alternative"
                } else {
                    shared += 1;
                    "shared"
                }
            } else {
                missed.push(id);
                if hit && !early {
                    detail["gap"] = json!("invalid_transition");
                }
                "none"
            };
            detail["coverage"] = json!(coverage);
            if restored {
                let row = &mut milestones[i];
                if row["restorations"].is_null() {
                    row["restorations"] = json!([]);
                }
                row["restorations"].as_array_mut().unwrap().push(detail);
            } else {
                milestones[i] = detail;
            }
        }
        if n > 0 {
            let hit = matches(input, &previous.commands);
            suggested += usize::from(hit);
            if completed.is_empty() && premature.is_empty() {
                routes += 1;
                if !hit {
                    route_gaps.push(n);
                }
            }
            steps.push(json!({"at":n,"input":input,"candidates":previous.commands,"conflicts":previous.conflicts,"threats":previous.threats,"suggested":hit,"completed":completed,"early":premature,"live_missing":h.live_missing}));
            if n % 100 == 0 || n == total {
                eprintln!(
                    "explain {n}/{total} {:.1} inputs/s",
                    n as f64 / started.elapsed().as_secs_f64()
                );
            }
        }
        if n == total {
            passed = monitor.win.holds(&view)
                && oracle.require.current(&h)
                && h.failure.is_none()
                && h.rules.iter().all(|r| r.start.is_none());
        } else {
            previous = Advice::new(&scheduler, &h, &view, total - n, n, input);
        }
    }
    for (i, step) in oracle.milestones.iter().enumerate() {
        let id = step.id.as_str();
        let row = &mut milestones[i];
        row["eligible_at"] = json!(eligible[i]);
        row["first_at"] = json!(h.first.get(id));
        row["met_at"] = json!(h.times.get(id));
        if step.live == Some(true) {
            row["live_missing"] = json!(h.live_missing.contains(id));
        }
        if row["met_at"].is_null() && row["gap"].is_null() {
            row["gap"] = json!(if eligible[i].is_some() {
                "unreached"
            } else {
                "blocked"
            });
        }
    }
    let prerequisites=scheduler.requirements.iter().map(|((leaf,via),guards)|json!({
        "target":atom(leaf),"via":via.as_ref().map(atom),"common_guards":guards.iter().map(atom).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    Ok(
        json!({"passed":passed,"seed":seed,"prerequisites":prerequisites,"summary":{
        "inputs":total,"suggested":suggested,"route_inputs":routes,"route_suggested":routes-route_gaps.len(),
        "milestones":milestones.len(),"met":h.progress(),"transitions":transitions,"target_suggested":literal,
        "target_alternative":alternatives,"target_shared":shared,"target_verified":transitions-missed.len(),"alternative_checks":checks
    },"inputs":steps,"milestones":milestones,"missed_transitions":missed,"route_gaps":route_gaps,
    "execution":execution,"violation":h.failure,"live_missing":h.live_missing}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Game;

    fn replay(mut oracle: Value, inputs: Value) -> Result<Value> {
        let story = std::fs::read("target/timed.z3")?;
        let digest = Game::new(&story)?.program.story().sha256();
        oracle["story_sha256"] = json!(digest);
        oracle["version"] = json!(2);
        let model = json!({"story_sha256":digest,"rules":[
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"wait","requires":["global:5=0"],"effects":["global:5=1"]}
        ]});
        explain(
            &story,
            &model.to_string(),
            &oracle.to_string(),
            &inputs.to_string(),
        )
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn lost_live_target_reopens_and_replay_checks_its_restoration() -> Result<()> {
        let story = std::fs::read("target/scheduled.z3")?;
        let digest = Game::new(&story)?.program.story().sha256();
        let oracle = json!({"version":2,"story_sha256":digest,"milestones":[
            {"id":"active","reach":"global:5=1","live":true,"before":"global:12=0"},
            {"id":"later","reach":"global:5=3","after":{"earlier":"active"}}],
            "require":["active","later"],"win":"global:8>=2"})
        .to_string();
        let mut model = json!({"story_sha256":digest,"rules":[
            {"command":"fetch","requires":[],"effects":["global:5=1"]},
            {"command":"rest","requires":[],"effects":["global:5=3"]}]});
        for mode in [Mode::Scaffold, Mode::Execute, Mode::Causal] {
            let run = solve(&story, &model.to_string(), &oracle, 3, 1, 3, mode)?;
            assert_eq!(run["inputs"], json!(["fetch", "rest", "fetch"]), "{run}");
            assert_eq!(run["passed"], true);
        }
        let audit = |model: &Value, inputs: Value| {
            explain(
                &story,
                &model.to_string(),
                &oracle,
                &json!({"seed":1,"inputs":inputs}).to_string(),
            )
        };
        let lost = audit(&model, json!(["fetch", "rest"]))?;
        assert_eq!(lost["passed"], false);
        assert_eq!(lost["live_missing"], json!(["active"]));
        assert_eq!(lost["summary"]["met"], 1);
        let recovered = json!(["fetch", "rest", "pause"]);
        let restored = audit(&model, recovered.clone())?;
        assert_eq!(restored["passed"], true);
        assert_eq!(restored["summary"]["transitions"], 3);
        let step = &restored["milestones"][0];
        assert_eq!(step["met_at"], 1);
        assert_eq!(step["restorations"][0]["at"], 3);
        assert_eq!(step["restorations"][0]["alternative"], "fetch");
        assert_eq!(restored["inputs"][2]["completed"], json!(["active"]));
        model["rules"][0]["command"] = json!("rest");
        let wrong = audit(&model, recovered)?;
        assert_eq!(
            wrong["milestones"][0]["restorations"][0]["coverage"],
            "none"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn audit_reports_missing_previous_state_separately() -> Result<()> {
        let oracle = json!({"milestones":[{"id":"tick","before":"global:4=1","reach":"global:3=1"}],"require":"tick","win":"global:3=1"});
        let run = replay(oracle, json!({"seed":1,"inputs":["red"]}))?;
        assert_eq!(run["milestones"][0]["gap"], "before");
        assert_eq!(run["milestones"][0]["prepared"], false);
        assert_eq!(run["passed"], false);
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn audit_uses_previous_state_and_separates_route_gaps() -> Result<()> {
        let v = replay(
            json!({"milestones":[
            {"id":"vault","reach":"room=Signal Vault"},
            {"id":"tick","after":["vault"],"reach":"global:5=1",
                "execution":{"initial":"switch","states":[
                    {"id":"switch","target":"global:3=1","transitions":[{"when":"global:3=1","to":"count"}]},
                    {"id":"count","via":"global:5=0"}]}}
        ],"require":"tick","win":"global:5=1"}),
            json!({"seed":7,"inputs":["red","blue","wait"],"passed":false,"verdict":{"passed":false}}),
        )?;
        assert_eq!(v["passed"], true, "{v}");
        assert_eq!(v["summary"]["suggested"], 2);
        assert_eq!(v["summary"]["route_suggested"], 1);
        assert_eq!(v["summary"]["target_suggested"], 1);
        assert_eq!(v["route_gaps"], json!([2]));
        assert_eq!(v["inputs"][0]["candidates"], json!(["red"]));
        assert_eq!(v["execution"]["tick"][1], json!({"at":1,"state":"count"}));
        let m = &v["milestones"][1];
        assert_eq!(m["eligible_at"], 0);
        assert_eq!(m["met_at"], 3);
        assert_eq!(m["state"], "count");
        assert_eq!(m["target"], json!(["global:5=1"]));
        assert_eq!(m["via"], "global:5=0");
        assert_eq!(m["candidates"], json!(["wait"]));
        assert_eq!(m["suggested"], true);
        assert!(m["gap"].is_null());
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn same_prompt_dependency_and_unmodeled_observations() -> Result<()> {
        let v = replay(
            json!({"milestones":[
            {"id":"switch","reach":"global:3=1"},
            {"id":"also","after":["switch"],"reach":"global:3=1"},
            {"id":"blue","reach":"global:4=1"},
            {"id":"jam","reach":"text=Lock jammed."}
        ],"require":["also","blue","jam"],"win":"ended"}),
            json!({"seed":1,"inputs":["red","blue","open"]}),
        )?;
        assert_eq!(v["passed"], true, "{v}");
        assert_eq!(v["missed_transitions"], json!(["blue", "jam"]));
        assert_eq!(v["milestones"][1]["ready"], false);
        assert_eq!(v["milestones"][1]["coverage"], "shared");
        assert_eq!(v["milestones"][2]["gap"], "no_candidates");
        assert_eq!(v["milestones"][3]["gap"], "no_direct_target");
        assert_eq!(v["summary"]["route_inputs"], 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn early_occurrence_is_not_a_route_miss() -> Result<()> {
        let oracle = json!({"milestones":[
            {"id":"red","reach":"global:3=1"},
            {"id":"blue","after":["red"],"strict":true,"reach":"global:4=1"},
            {"id":"tick","after":["blue"],"reach":"global:5=1"}
        ],"require":"tick","win":"global:4=1"});
        let v = replay(oracle.clone(), json!({"seed":1,"inputs":["blue"]}))?;
        assert_eq!(v["passed"], false);
        assert_eq!(v["milestones"][0]["gap"], "unreached");
        assert_eq!(v["milestones"][1]["gap"], "early");
        assert_eq!(v["milestones"][2]["gap"], "blocked");
        assert_eq!(v["route_gaps"], json!([]));
        assert!(replay(oracle, json!({"seed":1,"inputs":[{"tick":false}]})).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn substitute_is_checked_without_changing_the_recording() -> Result<()> {
        let mut oracle = json!({"milestones":[
            {"id":"either","reach":{"any":["global:3=1","global:4=1"]}},
            {"id":"red","after":["either"],"strict":true,"reach":"global:3=1"}
        ],"require":"red","win":"global:3=1"});
        let recording = json!({"seed":3,"inputs":["blue","red"]});
        let v = replay(oracle.clone(), recording.clone())?;
        assert_eq!(v["passed"], true, "{v}");
        // A substitute must leave the strict successor attainable.
        assert_eq!(v["milestones"][0]["coverage"], "none");
        assert_eq!(v["summary"]["alternative_checks"], 1);
        oracle["milestones"][1]["rising"] = json!(true);
        let v = replay(oracle, recording)?;
        assert_eq!(v["passed"], true, "{v}");
        assert_eq!(v["milestones"][0]["suggested"], false);
        assert_eq!(v["milestones"][0]["alternative"], "red");
        assert_eq!(v["milestones"][0]["coverage"], "alternative");
        assert_eq!(v["milestones"][1]["first_at"], 2);
        assert_eq!(v["milestones"][1]["coverage"], "literal");
        assert_eq!(v["summary"]["target_suggested"], 1);
        assert_eq!(v["summary"]["target_alternative"], 1);
        assert_eq!(v["summary"]["target_verified"], 2);
        assert_eq!(v["missed_transitions"], json!([]));
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn alternative_must_be_live_and_legal() -> Result<()> {
        let story = std::fs::read("target/hazard.z3")?;
        let digest = Game::new(&story)?.program.story().sha256();
        let oracle = json!({"version":2,"story_sha256":digest,"milestones":[
            {"id":"marker","reach":{"any":["global:3=1","global:3=2"]}}
        ],"require":"marker","win":"global:3=2"});
        let model = json!({"story_sha256":digest,"rules":[
            {"command":"risk","requires":[],"effects":["global:3=1"]},
            {"command":"rescue","requires":[],"effects":["global:3=2"]}
        ]});
        let v = explain(
            &story,
            &model.to_string(),
            &oracle.to_string(),
            r#"{"seed":1,"inputs":["safe"]}"#,
        )?;
        assert_eq!(v["passed"], true, "{v}");
        assert_eq!(v["summary"]["alternative_checks"], 2);
        assert_eq!(v["milestones"][0]["coverage"], "none");
        assert_eq!(v["missed_transitions"], json!(["marker"]));
        Ok(())
    }
}

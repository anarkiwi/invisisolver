use super::{Mode, solve};
use crate::vm::Game;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

fn case(name: &str, rules: Value, mut oracle: Value) -> Result<(Vec<u8>, String, Value)> {
    let story = fs::read(format!("target/{name}.z3"))?;
    let digest = Game::new(&story)?.program.story().sha256();
    oracle["story_sha256"] = json!(digest);
    oracle["version"] = json!(2);
    let model = json!({"story_sha256":digest,"rules":rules});
    Ok((story, model.to_string(), oracle))
}

#[test]
#[ignore = "requires fixtures"]
fn first_occurrences_follow_the_gate_with_a_shared_budget() -> Result<()> {
    let (story, model, mut oracle) = case(
        "timed",
        json!([
            {"command":"blue","requires":[],"effects":["global:4=1"]},
            {"command":"wait","requires":["global:3=1","global:4=1"],"effects":["global:5=1","global:5=2"]},
            {"command":"red","requires":[],"effects":["global:3=1"]}
        ]),
        json!({"milestones":[
            {"id":"ticks","reach":"global:5=2","after":["second"]},
            {"id":"second","reach":"global:4=1","after":["first"],"strict":true},
            {"id":"first","reach":"global:3=1"}
        ],"require":["ticks"],"win":"global:5=2"}),
    )?;
    let run = |spec: &Value, depth, budget| {
        solve(
            &story,
            &model,
            &spec.to_string(),
            depth,
            1,
            budget,
            Mode::Scaffold,
        )
    };
    let result = run(&oracle, 4, 32)?;
    assert_eq!(result["passed"], true, "{result}");
    assert_eq!(result["inputs"], json!(["red", "blue", "wait", "wait"]));
    assert_eq!(
        result["verdict"]["met_at"],
        json!({"first":1,"second":2,"ticks":4})
    );
    assert_eq!(result["verdict"]["missed"], json!([]));
    for (depth, budget) in [(3, 32), (4, 3)] {
        let result = run(&oracle, depth, budget)?;
        assert_eq!(result["passed"], false, "{result}");
        assert!(result["executed"].as_u64().unwrap() <= budget as u64);
        assert!(!result["blocked"].is_null());
    }
    oracle["milestones"][2]["after"] = json!(["ticks"]);
    assert!(run(&oracle, 4, 32).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn postpone_a_first_occurrence_by_reversing_a_conjunct() -> Result<()> {
    let (story, model, mut oracle) = case(
        "zork1",
        json!([
            {"command":"open mailbox","requires":["room=West of House"],"effects":["set=small mailbox,11"]},
            {"command":"close mailbox","requires":["room=West of House"],"effects":["clear=small mailbox,11"]},
            {"command":"north","requires":["room=West of House"],"effects":["room=North of House"]},
            {"command":"west","requires":["room=North of House"],"effects":["room=West of House"]}
        ]),
        json!({"milestones":[
            {"id":"open","reach":"set=small mailbox,11"},
            {"id":"visit","reach":"room=North of House","after":["open"]},
            {"id":"return","reach":{"all":["room=North of House","set=small mailbox,11"]},"after":[{"earlier":"visit"}]}
        ],"require":"return","win":"room=North of House"}),
    )?;
    let run =
        |spec: &Value, mode, budget| solve(&story, &model, &spec.to_string(), 6, 1, budget, mode);
    assert_eq!(run(&oracle, Mode::Causal, 8)?["passed"], false);
    let report = run(&oracle, Mode::Destination, 8)?;
    assert_eq!(report["passed"], true, "{report}");
    assert_eq!(report["search"]["ordering_repairs"], 1);
    assert_eq!(
        report["inputs"],
        json!([
            "open mailbox",
            "close mailbox",
            "north",
            "west",
            "open mailbox",
            "north"
        ])
    );
    assert_eq!(run(&oracle, Mode::Destination, 7)?["passed"], false);
    let misleading = model.replace("close mailbox", "north");
    let failed = solve(
        &story,
        &misleading,
        &oracle.to_string(),
        6,
        1,
        8,
        Mode::Destination,
    )?;
    assert_eq!(failed["executed"], 2);
    assert_eq!(failed["blocked"]["reason"], "frontier");
    oracle["milestones"][2]["after"] = json!(["visit"]);
    let simultaneous = run(&oracle, Mode::Destination, 2)?;
    assert_eq!(simultaneous["passed"], true);
    assert_eq!(simultaneous["executed"], 2);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn accepts_a_live_alternative_and_rejects_fatal_success() -> Result<()> {
    let (story, model, mut oracle) = case(
        "hazard",
        json!([
            {"command":"risk","requires":[],"effects":["global:3=1"]},
            {"command":"safe","requires":[],"effects":["global:3=2"]}
        ]),
        json!({"milestones":[
            {"id":"unsafe","reach":"global:3=1"},
            {"id":"safe","reach":"global:3=2"}
        ],"require":{"any":["unsafe","safe"]},"win":"global:3!=0","never":"death"}),
    )?;
    let run = |spec: &Value| solve(&story, &model, &spec.to_string(), 1, 1, 4, Mode::Scaffold);
    let result = run(&oracle)?;
    assert_eq!(result["inputs"], json!(["safe"]), "{result}");
    assert_eq!(result["verdict"]["passed"], true);
    assert_eq!(result["verdict"]["met_at"], json!({"safe":1}));
    assert_eq!(result["search"]["last_progress_probe"], 2);
    let limited = solve(&story, &model, &oracle.to_string(), 1, 1, 1, Mode::Scaffold)?;
    assert_eq!(
        limited["search"],
        json!({
            "expanded":1, "duplicates":0, "generated":2, "pending":1,
            "death_prunes":1, "violation_prunes":0, "impossible_prunes":0,
            "last_progress_probe":0
        })
    );
    oracle["require"] = json!("unsafe");
    let failed = run(&oracle)?;
    assert_eq!(failed["passed"], false);
    assert!(!failed["blocked"].is_null());
    oracle["story_sha256"] = json!("0".repeat(64));
    assert!(run(&oracle).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn misleading_writer_does_not_count_as_a_verified_milestone() -> Result<()> {
    let (story, model, oracle) = case(
        "timed",
        json!([{"command":"wait","requires":[],"effects":["global:5=1"]}]),
        json!({"milestones":[{"id":"timer","reach":"global:5=1"}],
            "require":["timer"],"win":"room=Signal Vault"}),
    )?;
    let result = solve(&story, &model, &oracle.to_string(), 2, 1, 4, Mode::Scaffold)?;
    assert_eq!(result["passed"], false);
    assert_eq!(result["verdict"]["win"], true);
    assert_eq!(result["verdict"]["required"], false);
    assert_eq!(result["verdict"]["met_at"], json!({}));
    assert!(!result["blocked"].is_null());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn a_pending_obligation_drives_the_next_command() -> Result<()> {
    let (story, model, mut oracle) = case(
        "timed",
        json!([
        {"command":"red","requires":[],"effects":["global:3=1"]},
        {"command":"blue","requires":["global:3=1"],"effects":["global:4=1"]}]),
        json!({"milestones":[{"id":"switch","reach":"global:3=1"}],
            "require":"switch","win":"global:3=1",
            "rules":[{"id":"respond","when":"global:3=1","ensure":"global:4=1","within":1}]}),
    )?;
    let result = solve(
        &story,
        &model,
        &oracle.to_string(),
        2,
        1,
        10,
        Mode::Scaffold,
    )?;
    assert_eq!(result["passed"], true);
    assert_eq!(result["inputs"], json!(["red", "blue"]));
    assert_eq!(result["search"]["last_progress_probe"], 2);
    oracle["rules"][0]["within"] = json!(0);
    let result = solve(
        &story,
        &model,
        &oracle.to_string(),
        2,
        1,
        10,
        Mode::Scaffold,
    )?;
    assert_eq!(result["passed"], false);
    assert_eq!(result["pruned"], 1);
    assert_eq!(result["search"]["violation_prunes"], 1);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn strategy_supplies_missing_preconditions_and_rejects_a_late_branch() -> Result<()> {
    let (story, model, mut oracle) = case(
        "timed",
        json!([
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"blue","requires":[],"effects":["global:4=1"]},
            {"command":"wait","requires":[],"effects":["global:5=1"]}
        ]),
        json!({"milestones":[{"id":"tick","reach":"global:5=1",
        "execution":{"initial":"red","states":[
            {"id":"red","target":"global:3=1","transitions":[{"when":"global:3=1","to":"blue"}]},
            {"id":"blue","target":"global:4=1","transitions":[{"when":"global:4=1","to":"count"}]},
            {"id":"count","within":1}
        ]}}],"require":"tick","win":"global:5=1"}),
    )?;
    let run = |spec: &Value| solve(&story, &model, &spec.to_string(), 3, 1, 3, Mode::Execute);
    let plain = solve(&story, &model, &oracle.to_string(), 3, 1, 3, Mode::Scaffold)?;
    assert_eq!(plain["passed"], false);
    let partial = solve(&story, &model, &oracle.to_string(), 3, 1, 2, Mode::Execute)?;
    assert_eq!(partial["inputs"], json!(["red", "blue"]));
    assert_eq!(partial["search"]["last_progress_probe"], 0);
    let result = run(&oracle)?;
    assert_eq!(result["passed"], true, "{result}");
    assert_eq!(result["inputs"], json!(["red", "blue", "wait"]));
    assert_eq!(
        result["verdict"]["execution"]["tick"][2],
        json!({"state":"count","at":2})
    );
    oracle["milestones"][0]["execution"]["states"][0]["within"] = json!(1);
    oracle["milestones"][0]["execution"]["states"][0]["transitions"][0]["when"] =
        json!("global:4=1");
    let failed = run(&oracle)?;
    assert_eq!(failed["pruned"], 1);
    assert_eq!(failed["passed"], false);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn execution_selects_a_writer_by_its_guard() -> Result<()> {
    let (story, model, mut oracle) = case(
        "timed",
        json!([
            {"command":"wait","requires":["global:4=0"],"effects":["global:3=1"]},
            {"command":"red","requires":["global:5=0"],"effects":["global:3=1"]}
        ]),
        json!({"milestones":[{"id":"switch","reach":"global:3=1","execution":{
        "initial":"choose","states":[{"id":"choose","via":"global:5=0"}]}}],
        "require":"switch","win":"global:3=1"}),
    )?;
    let run = |spec: &Value| solve(&story, &model, &spec.to_string(), 1, 1, 1, Mode::Execute);
    let result = run(&oracle)?;
    assert_eq!(result["passed"], true);
    assert_eq!(result["inputs"], json!(["red"]));
    oracle["milestones"][0]["execution"]["states"][0]["via"] = json!("text=red");
    assert!(run(&oracle).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn protect_an_independent_tasks_live_prerequisite() -> Result<()> {
    let (story, model, oracle) = case(
        "timed",
        json!([
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"blue","requires":["global:3=0"],"effects":["global:4=1"]}
        ]),
        json!({"milestones":[
        {"id":"red","reach":"global:3=1"},
        {"id":"blue","reach":{"all":["global:4=1","global:3=0"]}}
    ],"require":["red","blue"],"win":"global:3=1"}),
    )?;
    let run = |mode| solve(&story, &model, &oracle.to_string(), 2, 1, 2, mode);
    assert_eq!(run(Mode::Execute)?["passed"], false);
    let planned = run(Mode::Causal)?;
    assert_eq!(planned["inputs"], json!(["blue", "red"]));
    assert_eq!(planned["passed"], true);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn deadline_precedes_shared_work_and_met_alternatives_are_left_alone() -> Result<()> {
    let (story, model, mut oracle) = case(
        "timed",
        json!([
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"blue","requires":[],"effects":["global:4=1"]}
        ]),
        json!({"milestones":[
        {"id":"red","reach":"global:3=1"},
        {"id":"blue","reach":"global:4=1","execution":{"initial":"go","states":[{"id":"go","within":1}]}}
    ],"require":["red","blue"],"win":"global:3=1"}),
    )?;
    let planned = solve(&story, &model, &oracle.to_string(), 2, 1, 2, Mode::Causal)?;
    assert_eq!(planned["inputs"], json!(["blue", "red"]));
    assert_eq!(planned["pruned"], 0);
    oracle["milestones"] = json!([{"id":"either","reach":{"all":[
        {"any":["global:3=1","global:5=0"]},{"not":{"any":["global:4=0","global:5=1"]}}
    ]}}]);
    oracle["require"] = json!("either");
    oracle["win"] = json!("global:4=1");
    let planned = solve(&story, &model, &oracle.to_string(), 1, 1, 1, Mode::Causal)?;
    assert_eq!(planned["inputs"], json!(["blue"]));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn prior_state_is_a_live_target_even_without_an_ordering_edge() -> Result<()> {
    let (story, model, oracle) = case(
        "timed",
        json!([
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"blue","requires":[],"effects":["global:4=1"]}
        ]),
        json!({"milestones":[{"id":"blue","before":"global:3=1","reach":"global:4=1"}],
        "require":"blue","win":"global:4=1"}),
    )?;
    for mode in [Mode::Scaffold, Mode::Execute, Mode::Causal] {
        let planned = solve(&story, &model, &oracle.to_string(), 2, 1, 2, mode)?;
        assert_eq!(planned["inputs"], json!(["red", "blue"]));
        assert_eq!(planned["passed"], true);
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn defer_live_return_while_a_machine_uses_the_item() -> Result<()> {
    let (story, model, oracle) = case(
        "world",
        json!([{"command":"ada, put coin in pouch","requires":["in=coin:Ada"],"effects":["in=coin:pouch"]}]),
        json!({"milestones":[
            {"id":"stored","live":true,"reach":"in=coin:pouch"},
            {"id":"deliver","reach":"in=coin:box","execution":{"initial":"fetch","states":[
                {"id":"fetch","target":"in=coin:Ada","transitions":[{"when":"in=coin:Ada","to":"deliver"}]},
                {"id":"deliver","target":"in=Ada:Hub"}
            ]}}
        ],"require":["stored","deliver"],"win":"in=coin:pouch"}),
    )?;
    let run = json!({"seed":1,"inputs":["ada, east","ada, open hatch","ada, north","ada, open chest","ada, open pouch","ada, take coin","ada, south"]});
    let report = super::audit::explain(&story, &model, &oracle.to_string(), &run.to_string())?;
    let inputs = &report["inputs"];
    assert_eq!(inputs[5]["live_missing"], json!(["stored"]));
    assert_eq!(inputs[6]["conflicts"][0]["goal"], "stored", "{report}");
    assert_eq!(inputs[6]["conflicts"][0]["prefer_first"], "deliver");
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn continue_a_guarded_counter_when_the_vm_confirms_the_increment() -> Result<()> {
    let (story, model, oracle) = case(
        "timed",
        json!([
            {"command":"red","requires":[],"effects":["global:3=1"]},
            {"command":"blue","requires":["global:3=1"],"effects":["global:4=1"]},
            {"command":"open","requires":["global:5=1"],"effects":["global:6=1"]},
            {"command":"wait","requires":["global:4=1","global:5=0"],"effects":["global:5=1"]},
            {"command":"wait","requires":["global:5=1"],"effects":["global:5=2"]}
        ]),
        json!({"milestones":[
            {"id":"signal","reach":"global:6=1"},
            {"id":"tick","reach":"global:5=2"}
        ],"require":{"any":["signal","tick"]},"win":"global:5=2"}),
    )?;
    let run = |model: &str, mode| solve(&story, model, &oracle.to_string(), 4, 1, 4, mode);
    assert_eq!(run(&model, Mode::Causal)?["passed"], false);
    let report = run(&model, Mode::Destination)?;
    assert_eq!(report["passed"], true, "{report}");
    assert_eq!(report["inputs"], json!(["red", "blue", "wait", "wait"]));
    assert_eq!(report["search"]["counter_continuations"], 1);
    let no_tick = run(&model.replace("wait", "look"), Mode::Destination)?;
    assert_eq!(no_tick["passed"], false);
    assert!(no_tick["search"]["counter_continuations"].is_null());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_loan_requires_an_active_shared_load() -> Result<()> {
    use super::{Goals, Monitor, View};
    let load = json!({"all":["in=sword:trophy case", "in=brass lantern:trophy case"]});
    let (story, _, oracle) = case(
        "zork1",
        json!([]),
        json!({"milestones":[
            {"id":"rest","reach":"in=sword:Living Room","live":true},
            {"id":"load","reach":load,"before":load}
        ], "require":["rest","load"], "win":"room=Kitchen"}),
    )?;
    let mut vm = crate::goal::boot(&story, 1)?;
    let prefix = ["n", "e", "open window", "w", "w"].map(String::from);
    crate::begin(&mut vm, &prefix)?;
    let actor = Some(crate::objects::resolve("cretin", &vm)?);
    let model = serde_json::from_value(oracle)?;
    let (monitor, mut history) = Monitor::new(&model, &vm)?;
    let goals = Goals::compile(&monitor, &history);
    let mut check = |n: usize, vm: &crate::vm::Vm, loan: bool| {
        let view = View {
            vm,
            text: "",
            visited: &Default::default(),
            ended: false,
        };
        monitor.observe(&mut history, &view, n, None);
        assert_eq!(
            goals
                .loans(1, &monitor, &history, vm.memory(), actor)
                .contains(&0),
            loan
        );
        assert_eq!(history.progress(), usize::from(n == 0 || n == 3));
    };
    check(0, &vm, false);
    for (n, line) in ["get sword", "get lantern", "drop sword"]
        .into_iter()
        .enumerate()
    {
        vm.line(line)?;
        vm.run(&Default::default())?;
        check(n + 1, &vm, n == 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn exploration_retries_can_advance_an_unobserved_clock() -> Result<()> {
    let (story, model, oracle) = case(
        "counter",
        json!([{"command":"wait","requires":[],"effects":["global:3=2"]}]),
        json!({"milestones":[{"id":"boot","reach":{"not":"death"}}],"require":"boot","win":"global:3=2"}),
    )?;
    let run = |mode| solve(&story, &model, &oracle.to_string(), 3, 1, 3, mode);
    let limited = run(Mode::ExploreOnce)?;
    assert_eq!(limited["blocked"]["reason"], "novelty", "{limited}");
    assert_eq!(limited["executed"], 1);
    assert_eq!(limited["search"]["pending"], 1);
    let retried = run(Mode::Explore)?;
    assert_eq!(retried["inputs"], json!(["wait", "wait"]));
    assert_eq!(retried["search"]["exploration"]["retried"], 1);
    assert_eq!(retried["verdict"]["win"], true);
    Ok(())
}

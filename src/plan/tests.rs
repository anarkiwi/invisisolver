use super::solve;
use crate::vm::Game;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

fn model(story: &[u8], rules: Value) -> Result<String> {
    let digest = Game::new(story)?.program.story().sha256();
    Ok(json!({"story_sha256": digest, "rules": rules}).to_string())
}

#[test]
#[ignore = "requires fixtures"]
fn kitchen_requires_open_window_and_respects_limits() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let rules = include_str!("../../tests/plans/house.json");
    let plan = |depth, budget| solve(&story, rules, "room=Kitchen", depth, 1, budget);
    assert_eq!(plan(4, 4)?, ["north", "east", "open window", "west"]);
    assert!(plan(3, 100).is_err());
    assert!(plan(4, 1).is_err());
    assert!(solve(&story, rules, "room=West of House", 1, 1, 1)?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn cyclic_dependencies_need_an_independent_writer() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let mut rules = json!([
        {"command":"get leaflet","requires":["set=small mailbox,11"],"effects":["in=leaflet:cretin"]},
        {"command":"look","requires":["in=leaflet:cretin"],"effects":["set=small mailbox,11"]}
    ]);
    let plan = |rules| {
        solve(
            &story,
            &model(&story, rules)?,
            "in=leaflet:cretin",
            2,
            1,
            10,
        )
    };
    assert!(plan(rules.clone()).is_err());
    rules.as_array_mut().unwrap().push(json!(
        {"command":"open mailbox","requires":[],"effects":["set=small mailbox,11"]}
    ));
    assert_eq!(plan(rules)?, ["open mailbox", "get leaflet"]);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn only_a_verified_actor_effect_counts() -> Result<()> {
    let story = fs::read("target/suspended.z3")?;
    let rules = model(
        &story,
        json!([
            {"command":"poet, plug in pedestal","requires":["global:190=0"],"effects":["global:190=3"]},
            {"command":"whiz, plug in pedestal","requires":["global:190=0"],"effects":["global:190=3"]}
        ]),
    )?;
    assert_eq!(
        solve(&story, &rules, "global:190=3", 1, 1, 10)?,
        ["whiz, plug in pedestal"]
    );
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn rejects_mismatched_story_and_malformed_rules() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let rule = json!({"command":"north","requires":[],"effects":["room=North of House"]});
    let plan = |input: &str| solve(&story, input, "room=North of House", 1, 1, 10);
    let wrong = json!({"story_sha256":"0".repeat(64),"rules":[rule]});
    assert!(plan(&wrong.to_string()).is_err());
    for invalid in [
        json!({"command":"north","effects":["room=North of House"]}),
        json!({"command":"north","requires":[]}),
        json!({"requires":["global:240=0"],"command":"north","effects":["room=North of House"]}),
        json!({"requires":[],"command":"north","effects":["text=North"]}),
    ] {
        assert!(
            plan(&model(&story, json!([rule, invalid]))?).is_err(),
            "{invalid}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn phases_share_command_budget_and_check_final_state() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let plan = |budget| {
        solve(
            &story,
            include_str!("../../tests/plans/house.json"),
            "goals=tests/goals/mailbox.json",
            3,
            1,
            budget,
        )
    };
    assert!(plan(2).is_err());
    assert_eq!(plan(3)?, ["open mailbox", "get leaflet", "close mailbox"]);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn prune_death_before_success_and_before_the_next_input() -> Result<()> {
    let story = fs::read("target/hazard.z3")?;
    let mut rules = json!([
        {"command":"risk","requires":[],"effects":["global:3=1"]},
        {"command":"rescue","requires":["global:3=1"],"effects":["global:3=2"]}
    ]);
    let plan = |rules: &Value, goal| solve(&story, &model(&story, rules.clone())?, goal, 2, 1, 4);
    for goal in ["global:3=1", "global:3=2"] {
        let err = plan(&rules, goal).unwrap_err();
        assert!(format!("{err:#}").contains("no route"));
    }
    rules
        .as_array_mut()
        .unwrap()
        .push(json!({"command":"safe","requires":[],"effects":["global:3=2"]}));
    assert_eq!(plan(&rules, "global:3=2")?, ["safe"]);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn compare_guard_uses_matching_stores_and_retries_aliases() -> Result<()> {
    let story = fs::read("target/timed.z3")?;
    let rules = model(
        &story,
        json!([
            {"command":"red","requires":["global:3=0"],"effects":["global:3=1"]},
            {"command":"wait","requires":[],"effects":["global:3=0"]},
            {"command":"look","requires":["global:3!=0"],"effects":["global:4=1"]},
            {"command":"blue","requires":["global:3!=0"],"effects":["global:4=1"]}
        ]),
    )?;
    assert_eq!(
        solve(&story, &rules, "global:4=1", 2, 1, 5)?,
        ["red", "blue"]
    );
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn random_turn_only_retries_an_applicable_unfinished_action() -> Result<()> {
    use super::{Index, Leaf};
    use crate::{begin, goal, objects};
    let story = fs::read("target/zork1.z3")?;
    let rules = model(
        &story,
        json!([
            {"command":"north","requires":[],"effects":["room=North of House"]},
            {"command":"open mailbox","requires":["room=West of House"],"effects":["set=small mailbox,11"]},
            {"command":"close mailbox","requires":["room=North of House"],"effects":["clear=small mailbox,11"]}
        ]),
    )?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let index = Index::compile(&vm, serde_json::from_str(&rules)?)?;
    let id = objects::resolve("small mailbox", &vm)?;
    assert!(!index.retry(&vm, 0, &Leaf::Room("North of House".into())));
    let open = Leaf::Flag(id, 11, true);
    assert!(index.retry(&vm, 1, &open));
    vm.line("open mailbox")?;
    vm.run(&Default::default())?;
    assert!(!index.retry(&vm, 1, &open));
    assert!(!index.retry(&vm, 2, &Leaf::Flag(id, 11, false)));
    Ok(())
}

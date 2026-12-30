use super::super::{Model, Run, judge};
use crate::vm::Game;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

fn play(story: &[u8], mut spec: Value, inputs: &[&str]) -> Result<Value> {
    spec["story_sha256"] = json!(Game::new(story)?.program.story().sha256());
    let model: Model = serde_json::from_value(spec)?;
    let run: Run = serde_json::from_value(json!({"seed":1,"inputs":inputs}))?;
    judge(story, &model, run)
}

#[test]
#[ignore = "requires tests/fixtures.sh"]
fn ordered_transitions_allow_recovery_without_restarting() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let spec = json!({"version":2,"milestones":[
        {"id":"hall","reach":"in=Ada:Hall"},
        {"id":"vault","reach":"in=Ada:Vault","after":["hall"],"execution":{
            "initial":"choose","states":[
                {"id":"choose","transitions":[
                    {"when":"in=Ada:Hall","to":"open"},
                    {"when":"clear=hatch,1","to":"recover"}]},
                {"id":"open","target":"set=hatch,1","transitions":[
                    {"when":"in=Ada:Hub","to":"recover"},
                    {"when":"set=hatch,1","to":"cross"}]},
                {"id":"recover","target":"in=Ada:Hall","transitions":[
                    {"when":"in=Ada:Hall","to":"open"}]},
                {"id":"cross","target":"in=Ada:Vault","within":1,"while":"in=Ada:Hall",
                 "transitions":[{"when":"in=Ada:Vault","to":"choose"}]}
            ]}}
    ],"require":["vault"],"win":"in=Ada:Vault"});
    let direct = play(
        &story,
        spec.clone(),
        &["ada, east", "ada, open hatch", "ada, north"],
    )?;
    assert_eq!(direct["passed"], true, "{direct}");
    assert_eq!(
        direct["execution"]["vault"],
        json!([
            {"state":"choose","at":1},{"state":"open","at":1},{"state":"cross","at":2}
        ])
    );
    let retry = play(
        &story,
        spec,
        &[
            "ada, east",
            "ada, west",
            "ada, east",
            "ada, open hatch",
            "ada, north",
        ],
    )?;
    assert_eq!(retry["passed"], true, "{retry}");
    assert_eq!(
        retry["execution"]["vault"],
        json!([
            {"state":"choose","at":1},{"state":"open","at":1},{"state":"recover","at":2},
            {"state":"open","at":3},{"state":"cross","at":4}
        ])
    );
    Ok(())
}

#[test]
#[ignore = "requires tests/fixtures.sh"]
fn activation_and_single_transition_per_input() -> Result<()> {
    let story = fs::read("target/timed.z3")?;
    let spec = json!({"version":2,"milestones":[
        {"id":"tick","reach":"global:5=1","execution":{
            "initial":"start","when":"global:3=1","states":[
                {"id":"start","transitions":[{"when":"global:3=1","to":"armed"}]},
                {"id":"armed","within":1,"transitions":[{"when":"global:3=1","to":"count"}]},
                {"id":"count","target":"global:5=1","within":1}
            ]}}
    ],"require":["tick"],"win":"global:5=1"});
    let report = play(&story, spec, &["wait", "red", "blue", "wait"])?;
    assert_eq!(report["passed"], true, "{report}");
    assert_eq!(
        report["execution"]["tick"],
        json!([
            {"state":"start","at":2},{"state":"armed","at":2},{"state":"count","at":3}
        ])
    );
    Ok(())
}

fn timed() -> Value {
    json!({"version":2,"milestones":[
        {"id":"switch","reach":"global:3=1","execution":{
            "initial":"ready","states":[
                {"id":"ready","target":"global:3=1","within":2,"while":"global:4=0"}
            ]}}
    ],"require":["switch"],"win":"global:3=1"})
}

#[test]
#[ignore = "requires tests/fixtures.sh"]
fn completion_wins_on_deadline_but_cannot_undo_a_violation() -> Result<()> {
    let story = fs::read("target/timed.z3")?;
    let exact = play(&story, timed(), &["wait", "red", "blue"])?;
    assert_eq!(exact["passed"], true, "{exact}");
    assert_eq!(
        exact["execution"]["switch"],
        json!([{"state":"ready","at":0}])
    );
    for (inputs, reason, at) in [
        (&["wait", "wait", "red"][..], "deadline", 2),
        (&["blue", "red"][..], "while", 1),
    ] {
        let failed = play(&story, timed(), inputs)?;
        assert_eq!(failed["win"], true);
        assert_eq!(failed["passed"], false);
        assert_eq!(failed["violation"]["reason"], reason);
        assert_eq!(failed["violation"]["at"], at);
    }
    Ok(())
}

#[test]
#[ignore = "requires tests/fixtures.sh"]
fn validates_machine_before_activation() -> Result<()> {
    let story = fs::read("target/timed.z3")?;
    for (path, value) in [
        ("/version", json!(1)),
        ("/milestones/0/execution/initial", json!("missing")),
        (
            "/milestones/0/execution/states",
            json!([{"id":"ready"},{"id":"ready"}]),
        ),
        (
            "/milestones/0/execution/states",
            json!([{"id":"ready"},{"id":"unused"}]),
        ),
        (
            "/milestones/0/execution/states",
            json!([{"id":"ready","transitions":[{"to":"missing","when":"global:3=1"}]}]),
        ),
        (
            "/milestones/0/execution/states/0/target",
            json!("unknown=predicate"),
        ),
    ] {
        let mut spec = timed();
        spec["milestones"][0]["execution"]["when"] = json!("global:5=2");
        *spec.pointer_mut(path).unwrap() = value;
        assert!(play(&story, spec.clone(), &[]).is_err(), "{spec}");
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn before_can_be_consumed_and_requires_a_real_prior_boundary() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let mut spec = json!({"version":2,"milestones":[
        {"id":"east","before":"in=Ada:Hub","reach":"in=Ada:Hall"},
        {"id":"north","before":"in=Ada:Hall","reach":"in=Ada:Vault"}
    ],"require":"east","win":"in=Ada:Hall"});
    let valid = play(&story, spec.clone(), &["ada, east"])?;
    assert_eq!(valid["passed"], true);
    assert_eq!(valid["needs_preparation"], json!([]));
    spec["milestones"][0]["before"] = json!("set=hatch,1");
    let early = play(&story, spec.clone(), &["ada, east", "ada, open hatch"])?;
    assert_eq!(early["unprepared_at"]["east"], 1);
    assert_eq!(early["missed"], json!(["east"]));
    assert_eq!(early["passed"], false);
    spec["milestones"][0]["rising"] = json!(true);
    let recovered = play(
        &story,
        spec.clone(),
        &["ada, east", "ada, open hatch", "ada, west", "ada, east"],
    )?;
    assert_eq!(recovered["met_at"]["east"], 4);
    assert_eq!(recovered["unprepared_at"]["east"], 1);
    spec["milestones"][0]["reach"] = json!("in=Ada:Hub");
    spec["milestones"][0]["before"] = json!("in=Ada:Hub");
    assert_eq!(play(&story, spec.clone(), &[])?["unprepared_at"]["east"], 0);
    spec["version"] = json!(1);
    assert!(play(&story, spec, &[]).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn counter_budget_charges_the_exit_and_keeps_the_original_trigger() -> Result<()> {
    let story = fs::read("target/timed.z3")?;
    let inputs = ["red", "blue", "blue", "wait", "wait"];
    let mut spec = json!({"version":2,"milestones":[{"id":"finish","reach":"global:5=2"}],
        "rules":[{"id":"clock","when":"global:3=1","ensure":"global:5=2","budget":{"global":5,"limit":2}}],
        "require":"finish","win":"global:5=2"});
    let valid = play(&story, spec.clone(), &inputs)?;
    assert_eq!(valid["passed"], true);
    assert_eq!(valid["responses"]["clock"], 1);
    assert_eq!(
        play(&story, spec.clone(), &inputs[..4])?["pending"]["clock"],
        1
    );
    spec["rules"][0]["budget"]["limit"] = json!(1);
    let error = play(&story, spec.clone(), &inputs)?;
    assert_eq!(error["violation"]["triggered"], 1);
    assert_eq!(error["violation"]["at"], 5);
    assert_eq!(error["violation"]["reason"], "budget");
    spec["rules"][0]["budget"]["global"] = json!(240);
    assert!(play(&story, spec.clone(), &inputs).is_err());
    spec["rules"][0].as_object_mut().unwrap().remove("budget");
    assert!(play(&story, spec.clone(), &inputs).is_err());
    spec["rules"] = json!([]);
    spec["milestones"][0]["execution"] =
        json!({"initial":"count","states":[{"id":"count","budget":{"global":5,"limit":1}}]});
    let missed = play(&story, spec.clone(), &inputs)?;
    assert_eq!(missed["violation"]["milestone"], "finish");
    assert_eq!(missed["violation"]["entered"], 0);
    assert_eq!(missed["passed"], false);
    spec["milestones"][0]["execution"]["states"][0]["budget"]["limit"] = json!(2);
    assert_eq!(play(&story, spec, &inputs)?["passed"], true);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_counts_direct_children_and_tracks_transfers() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let mut spec = json!({"version":2,"milestones":[
        {"id":"unloaded","reach":"contents:Ada=0"},
        {"id":"carried","reach":{"all":["contents:Ada>=1","contents:pouch=0","contents:chest=1"]}}
    ],"require":["unloaded","carried"],"win":"in=coin:Ada"});
    let result = play(
        &story,
        spec.clone(),
        &[
            "ada, east",
            "ada, open hatch",
            "ada, north",
            "ada, open chest",
            "ada, open pouch",
            "ada, take coin",
        ],
    )?;
    assert_eq!(result["passed"], true);
    assert_eq!(result["met_at"], json!({"unloaded":0,"carried":6}));
    for bad in [
        "contents:Ada=-1",
        "contents:Ada",
        "contents:Ada!1",
        "contents:unknown=0",
    ] {
        spec["win"] = json!(bad);
        assert!(play(&story, spec.clone(), &[]).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn a_single_input_can_exceed_a_counter_budget() -> Result<()> {
    let story = fs::read("target/scheduled.z3")?;
    let mut spec = json!({"version":2,"milestones":[{"id":"rest","reach":"global:5=3"}],
        "rules":[{"id":"clock","when":"global:5=0","ensure":"global:5=3","within":1,"budget":{"global":5,"limit":2}}],
        "require":"rest","win":"global:5=3"});
    let result = play(&story, spec.clone(), &["rest"])?;
    assert_eq!(result["violation"]["elapsed"], 3);
    assert_eq!(result["passed"], false);
    spec["rules"][0]["budget"]["limit"] = json!(3);
    assert_eq!(play(&story, spec.clone(), &["rest"])?["passed"], true);
    spec["version"] = json!(1);
    assert!(play(&story, spec, &["rest"]).is_err());
    Ok(())
}

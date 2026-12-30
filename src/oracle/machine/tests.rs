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

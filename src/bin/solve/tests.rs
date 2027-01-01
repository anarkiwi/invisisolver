use super::*;
use serde_json::json;
use std::process::Command;

#[test]
fn combine_independent_changes_from_just_one_prompt() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("symbolic.z3");
    let run = Command::new("inform6")
        .args(["-w", "-~S", "-v3", "tests/fixtures/symbolic.inf"])
        .arg(&path)
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let story = Story::new(fs::read(&path)?)?;
    let ir = dir.path().join("ir.json");
    let coverage = dir.path().join("coverage.json");
    let mut data = json!({"story":{"sha256":story.sha256()},"dictionary":story.dictionary()?});
    let dictionary = data["dictionary"].as_array().unwrap().clone();
    data["dictionary"]
        .as_array_mut()
        .unwrap()
        .retain(|w| w["text"] != "extra");
    fs::write(&ir, serde_json::to_vec(&data)?)?;
    fs::write(
        &coverage,
        serde_json::to_vec(&json!({"sha256":story.sha256(),"edges":[]}))?,
    )?;
    let mut opts = Options {
        story: path,
        ir,
        score: 8,
        turns: 2,
        states: Some(1),
        backward: false,
        query: Some(dir.path().join("query.smt2")),
        budget: 10000,
        seed: 1,
        coverage: Some(coverage),
    };
    let answer = solve(&opts)?;
    assert_eq!(answer.len(), 2);
    assert_ne!(answer[0], answer[1]);
    opts.turns = 1;
    assert!(solve(&opts).unwrap_err().to_string().contains("unsat"));
    opts.turns = 3;
    opts.score = 9;
    assert!(solve(&opts).unwrap_err().to_string().contains("unsat"));
    data["dictionary"] = json!(
        dictionary
            .iter()
            .filter(|w| w["text"] == "extra")
            .collect::<Vec<_>>()
    );
    fs::write(&opts.ir, serde_json::to_vec(&data)?)?;
    opts.score = 14;
    opts.turns = 2;
    assert!(
        solve(&opts)
            .unwrap_err()
            .to_string()
            .contains("diverged on turn 2")
    );
    data["story"]["sha256"] = json!("unrelated");
    fs::write(&opts.ir, serde_json::to_vec(&data)?)?;
    assert!(
        solve(&opts)
            .unwrap_err()
            .to_string()
            .contains("hash mismatch")
    );
    Ok(())
}

#[test]
fn compose_exit_from_prior_room_and_grammar_arguments() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("exit.z3");
    let run = Command::new("inform6")
        .args(["-w", "-~S", "-v3", "tests/fixtures/symbolic-exit.inf"])
        .arg(&path)
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let story = Story::new(fs::read(&path)?)?;
    let ir = dir.path().join("ir.json");
    let words = story.dictionary()?;
    let word = |s: &str| words.iter().find(|w| w.text == s).unwrap();
    let objects = story.objects()?;
    let id = |s: &str| objects.iter().find(|o| o.name == s).unwrap().id;
    let data = json!({"story":{"sha256":story.sha256()},"dictionary":words,
        "exits":{"directions":[{"number":1,"words":["advanc"]}],"exits":[
            {"object":id("start"),"direction":1,"attribute":{"object":id("lever")}},
            {"object":id("middle"),"direction":1}]},
        "syntax":{"alternatives":[{"aliases":[word("attach")],"slots":[{"aliases":[],"find":0},{"aliases":[word("to")],"find":0}]}]}});
    fs::write(&ir, serde_json::to_vec(&data)?)?;
    let opts = Options {
        story: path,
        ir,
        score: 9,
        turns: 3,
        states: Some(2),
        backward: false,
        query: Some(dir.path().join("query.smt2")),
        budget: 10000,
        seed: 1,
        coverage: None,
    };
    let answer = solve(&opts)?;
    assert_eq!(
        answer,
        [
            Input::Line("attach cord to lever".into()),
            Input::Line("advanc".into()),
            Input::Line("advanc".into())
        ]
    );
    Ok(())
}

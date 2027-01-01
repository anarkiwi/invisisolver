use super::*;
use std::process::Command;

#[test]
fn recursion_property_and_timer_edges_are_separate_from_definite_targets() -> Result<()> {
    let ir = json!({
        "routines":[{"instructions":[{"pc":1,"op":"get_prop","origins":[[],[{"constant":4}]]},
          {"pc":2,"call":{"targets":null},"origins":[[{"result":1}]]},{"pc":3}],
          "guard_expressions":[{"pc":5,"op":"jz"}]}],
        "objects":[{"fields":[{"property":4,"candidate_routine":44},{"property":9,"candidate_routine":66}]}],
        "dependencies":{"routines":[{"accesses":[{"pc":3,"writes":[4,7]}]}]},
        "effect_paths":{"roots":[{"stage":10,"context":0}],
          "contexts":[{"routine":20,"sites":[{"pc":2,"unresolved":true,"property_call":{"candidates":[{"context":1}]}}]},
            {"routine":44,"sites":[{"pc":3,"callees":[0],"guards":[{"pc":5,"when":true}]}]}],
          "queues":[{"invocations":[{"pc":6}],"registrations":[{"packed":22,"context":1}]}]},
        "exits":{"readers":[{"at":12,"rules":[{"size":3,"deeds":[{"datum":{"returned":{"by":8}}}]}]}],
          "exits":[{"reader":12,"size":3,"routine":90},{"reader":13,"size":3,"routine":92}]}
    });
    let graph = extract(&ir)?;
    assert_eq!(
        graph["summaries"]["0"],
        json!({"contexts":[0,1],"writes":[3],"open":[2],"predicates":[5]})
    );
    assert_eq!(
        graph["edges"],
        json!({"2":[44],"3":[20],"6":[44],"8":[90],"10":[20]})
    );
    assert_eq!(graph["writers"]["7"], json!([3]));
    assert!(closure(9, &[]).is_err());
    Ok(())
}

#[test]
fn independent_replays_detect_a_corrupt_effect() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("game.z3");
    assert!(
        Command::new("inform6")
            .args(["-w", "-~S", "-v3", "tests/fixtures/symbolic.inf"])
            .arg(&path)
            .status()?
            .success()
    );
    let bytes = fs::read(path)?;
    let story = Story::new(bytes.clone())?;
    let mut nodes = BTreeMap::new();
    for pc in story.layout().initial_pc..story.layout().length {
        if let Ok(i) = story.decode(pc) {
            nodes.insert(pc, json!(i));
        }
    }
    let mut graph = json!({"nodes":nodes,"edges":{}});
    let inputs = dir.path().join("inputs");
    fs::write(&inputs, "alpha\nalpha\nbeta\n")?;
    let report = audit::run(story, &graph, 1, &[inputs.clone(), inputs.clone()])?;
    for r in array(&report["reports"]) {
        assert_eq!(r["score"], 8);
        assert_eq!(r["totals"]["gaps"], json!({}));
        assert!(number(&r["totals"]["branches"])? > 0);
    }
    for rule in graph["nodes"].as_object_mut().unwrap().values_mut() {
        if rule["op"] == "set_attr" {
            rule["op"] = json!("clear_attr");
        }
    }
    let report = audit::run(Story::new(bytes)?, &graph, 1, &[inputs])?;
    assert_eq!(report["reports"][0]["totals"]["gaps"]["wrong_byte"], 2);
    Ok(())
}

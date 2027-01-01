use super::{Result, backward};
use dezorkify::{Op, Story, recover_zil};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    process::Command,
};

fn fixture(name: &str) -> Result<Story> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("backward.z3");
    let run = Command::new("inform6")
        .args(["-w", "-~S", "-v3", &format!("tests/fixtures/{name}.inf")])
        .arg(&path)
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let story = Story::new(fs::read(path)?)?;
    Ok(story)
}
#[test]
#[ignore = "requires MLIR"]
fn score_guard_depends_on_callee_return_and_global_writer() -> Result<()> {
    let story = fixture("backward")?;
    let ir = recover_zil(&story, Default::default())?.ir;
    let pc = |op, value| {
        ir.routines
            .iter()
            .flat_map(|body| &body.instructions)
            .map(|line| line.insn)
            .find(|i| i.op == op && i.operands().last().unwrap().constant() == Some(value))
            .unwrap()
            .pc
    };
    let goal = pc(Op::Store, 17);
    let check = pc(Op::Je, 9);
    let returned = pc(Op::Ret, 9);
    let gate = pc(Op::Je, 4);
    let call = ir
        .routines
        .iter()
        .flat_map(|body| &body.instructions)
        .find(|line| line.insn.op == Op::Call && line.insn.next == check)
        .unwrap()
        .insn
        .pc;
    let ir = serde_json::to_value(&ir)?;
    let graph = backward::analyze(&story, &ir, &BTreeSet::new(), 17)?;
    assert_eq!(graph["roots"], json!([goal]));
    assert_eq!(graph["score_writers"], json!([pc(Op::Store, 2), goal]));
    assert_eq!(graph["open_calls"], json!([]));
    for (effect, branch) in [(goal, check), (returned, gate)] {
        assert_eq!(
            graph["guards"][effect.to_string()],
            json!([{"pc":branch,"when":true}])
        );
    }
    let deps: BTreeMap<u32, BTreeSet<u32>> = serde_json::from_value(graph["dependencies"].clone())?;
    for pair in [goal, check, call, returned, gate, pc(Op::Store, 4)].windows(2) {
        assert!(
            deps[&pair[0]].contains(&pair[1]),
            "missing {pair:?} in {deps:?}"
        );
    }
    let unrelated = pc(Op::Store, 91);
    assert!(deps.values().all(|row| !row.contains(&unrelated)));
    Ok(())
}

#[test]
#[ignore = "requires MLIR"]
fn property_contributions_and_recursive_containment() -> Result<()> {
    let story = fixture("backward-count")?;
    let objects = story.objects()?;
    let id = |name: &str| objects.iter().find(|o| o.name == name).unwrap().id;
    let ir = serde_json::to_value(recover_zil(&story, Default::default())?.ir)?;
    let graph = backward::analyze(&story, &ir, &BTreeSet::new(), 20)?;
    let evidence = &graph["obligations"];
    assert_eq!(evidence["positive_sum_once"], 11);
    let guards = evidence["predicates"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .as_array()
        .unwrap();
    assert!(guards.iter().any(|g| g["score"] == 11));
    let count = guards
        .iter()
        .find_map(|g| g["count_candidates"].get(0))
        .unwrap();
    assert_eq!(count["container"], id("box"));
    assert_eq!(count["required_result"], 2);
    assert_eq!(count["initial_matches"], json!([id("coin"), id("gem")]));
    for row in count["placement_candidates"].as_array().unwrap() {
        assert_eq!(row["initially_inside"], false);
        let pcs = row["direct_move_candidates"].as_array().unwrap();
        assert_eq!(pcs.len(), 1);
        assert_eq!(
            evidence["move_writers"][pcs[0].to_string()]["operands"][0]["small"],
            row["object"]
        );
    }
    Ok(())
}

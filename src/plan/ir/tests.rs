use super::*;
use serde_json::json;
use std::fs;

#[test]
fn exit_uses_dispatch_property_argument_origin_and_action() {
    let mut ir = json!({
        "objects":[{"id":3,"name":"gate","fields":[{"property":4,"candidate_routine":17}],
            "properties":[{"data":[0,1,0,2]},{"data":[0,3]}]},{"id":7,"name":"Tower"}],
        "dictionary":[{"address":1,"text":"barrier"},{"address":2,"text":"gate"}],
        "exits":{"directions":[{"number":5,"words":["up"]}],"exits":[
            {"object":6,"direction":5,"kind":"attribute","to":7,"attribute":{"object":3,"number":8,"set":true}},
            {"object":7,"direction":5,"kind":"to","to":9}]},
        "syntax":{"alternatives":[
            {"arity":1,"action":2,"relocated_action":1,"slots":[{"preposition":null}],"aliases":[{"text":"lift"}]},
            {"arity":1,"action":1,"slots":[{"preposition":null}],"aliases":[{"text":"lower"}]}]},
        "handler":[{"pc":11,"op":"je","operands":[{"variable":50},{"small":1},{"small":2}]},
            {"guards":[{"pc":11,"when":true}],"call":{"targets":[30],"arguments":[{"large":3}]}}],
        "helper":[{"pc":31,"op":"je","operands":[{"variable":50},{"small":2}]},
            {"guards":[{"pc":31,"when":true}],"origins":[[{"variable":1}]],
             "effects":[{"kind":"attribute","object":{"variable":1},"attribute":{"small":8},"value":true}]}]
    });
    let dispatcher = json!({"direct":[42],"action":[50],"stages":[{"sources":[{"phase":"direct","property":4}]}]});
    let ground = |data: &Value| {
        let code = Code {
            ir: data,
            dispatcher: &dispatcher,
            bodies: HashMap::from([(17, rows(&data["handler"])), (30, rows(&data["helper"]))]),
        };
        let mut rules = vec![];
        code.exits(&mut rules);
        rules
    };
    let rules = ground(&ir);
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0].requires, ["global:0=6", "set=#3,8"]);
    assert_eq!(rules[0].effects, ["global:0=7", "room=Tower"]);
    assert_eq!(rules[2].command, "lift gate");
    assert_eq!(rules[2].effects, ["set=#3,8"]);
    ir["helper"][1]["origins"][0] = json!([{"result":32}]);
    assert_eq!(ground(&ir).len(), 2);
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_uses_parent_test_and_replays() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let find = |name| objects::resolve(name, &vm);
    let item = find("leaflet")?;
    let holder = find("small mailbox")?;
    let player = find("cretin")?;
    let actor = (16..=255u8)
        .find(|v| goal::global(vm.memory(), v - 16) as u16 == player)
        .unwrap();
    let mut ir = json!({
        "schema":[1,2],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":5,"candidates":[{"routine":5,"direct":[25],"actor":[actor]}]},
        "objects":[{"id":item,"properties":[{"data":[0,1]}]},{"id":holder,"properties":[{"data":[0,2]}]}],
        "dictionary":[{"address":1,"text":"leaflet"},{"address":2,"text":"mailbox"}],
        "syntax":{"alternatives":[
            {"arity":1,"slots":[{"preposition":null}],"aliases":[{"text":"get"}],"handler":{"address":6}},
            {"arity":1,"slots":[{"preposition":null}],"aliases":[{"text":"open"}],"handler":{"address":7}}]},
        "routines":[{"id":6,"instructions":[{"call":{"targets":[8]}}]},
            {"id":7,"instructions":[{"effects":[{"kind":"attribute","object":{"variable":25},"attribute":{"small":11},"value":true}]}]},
            {"id":8,"instructions":[
            {"pc":11,"op":"get_parent","operands":[{"variable":25}]},
            {"pc":12,"op":"test_attr","operands":[{},{"small":18}],"origins":[[{"result":11}]]},
            {"pc":13,"op":"test_attr","operands":[{},{"small":11}],"origins":[[{"result":11}]],
             "guards":[{"pc":12,"when":true}],"branch":{"to":"rfalse","when":false}},
            {"effects":[{"kind":"move","object":{"variable":25},"parent":{"variable":actor}}]}]}]
    });
    let solve =
        |ir: &Value| super::super::solve(&story, &ir.to_string(), "in=leaflet:cretin", 2, 1, 2);
    assert_eq!(solve(&ir)?, ["open mailbox", "get leaflet"]);
    ir["routines"][2]["instructions"][2]["branch"]["when"] = json!(true);
    assert!(solve(&ir).is_err());
    ir["story"]["sha256"] = json!("wrong");
    assert!(
        solve(&ir)
            .unwrap_err()
            .to_string()
            .contains("another story")
    );
    ir["schema"] = json!([2, 0]);
    assert!(solve(&ir).unwrap_err().to_string().contains("schema"));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn invert_a_fatal_call_guard_before_attempting_the_action() -> Result<()> {
    let story = fs::read("target/hazard.z3")?;
    let vm = goal::boot(&story, 1)?;
    let pilot = objects::resolve("pilot", &vm)?;
    let harness = objects::resolve("harness", &vm)?;
    let mut ir = json!({
        "schema":[1,0],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":6,"candidates":[{"routine":6,"action":[66],"direct":[67],
            "stages":[{"sources":[{"phase":"direct","property":5}]}]}]},
        "objects":[{"id":harness,"name":"harness","properties":[{"data":[0,2]}],
            "fields":[{"property":5,"candidate_routine":30}]}],
        "dictionary":[{"address":2,"text":"harness"}],
        "syntax":{"alternatives":[
            {"arity":0,"slots":[],"aliases":[{"text":"jump"}],"handler":{"address":10}},
            {"arity":1,"action":7,"slots":[{"preposition":null}],"aliases":[{"text":"clip"}]}
        ]},
        "routines":[
            {"id":10,"entry":11,"instructions":[
                {"pc":11,"op":"jin","operands":[{"small":pilot},{"small":harness}],"successors":[12,13]},
                {"pc":12,"guards":[{"pc":11,"when":true}],"effects":[{"kind":"variable","variable":{"small":19},"value":{"small":3}}]},
                {"pc":13,"guards":[{"pc":11,"when":false}],"call":{"targets":[20]}}
            ]},
            {"id":20,"entry":21,"instructions":[{"pc":21}]},
            {"id":30,"entry":31,"instructions":[
                {"pc":31,"op":"je","operands":[{"variable":66},{"small":7}]},
                {"pc":32,"guards":[{"pc":31,"when":true}],"effects":[{"kind":"move","object":{"small":pilot},"parent":{"small":harness}}]}
            ]}
        ]
    });
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        r#"{"goals":[{"id":"land","reach":"global:3=3"},{"id":"fatal","never":"pc=15"}]}"#,
    )?;
    let run = |ir: &Value| {
        super::super::solve(
            &story,
            &ir.to_string(),
            file.path().to_str().unwrap(),
            2,
            1,
            2,
        )
    };
    assert_eq!(run(&ir)?, ["clip harness", "jump"]);
    ir["routines"][0]["instructions"][2]["guards"][0]["when"] = json!(true);
    assert!(run(&ir).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn recurring_death_limits_an_independent_prerequisite_chain() -> Result<()> {
    use crate::plan::Index;
    let story = fs::read("target/scheduled.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let base = goal::global(vm.memory(), 3) as usize;
    let packed = objects::word(vm.memory(), base + 22);
    let mut ir: Value = serde_json::from_str(include_str!("../../../tests/plans/timer.json"))?;
    ir["dictionary"] = json!([]);
    ir["story"] = json!({"sha256":vm.game.program.story().sha256()});
    ir["routines"][3] = json!({"id":u32::from(packed)*2,"instructions":[
        {"pc":601,"op":"inc","operands":[{"small":24}]},
        {"pc":603,"op":"je","operands":[{"variable":24},{"small":3}]},
        {"pc":607,"guards":[{"pc":603,"when":true}],
         "effects":[{"kind":"variable","variable":{"small":22},"value":{"small":2}}]},
        {"pc":610,"op":"je","operands":[{"variable":23},{"small":1}]},
        {"pc":614,"guards":[{"pc":603,"when":true},{"pc":610,"when":false}],"call":{"targets":[800]}}
    ]});
    ir["routines"].as_array_mut().unwrap().extend([
        json!({"id":800,"instructions":[{"pc":801}]}),
        json!({"id":900,"entry":901,"instructions":[{"pc":901,"effects":[
            {"kind":"variable","variable":{"small":23},"value":{"small":1}}]}]}),
    ]);
    ir["syntax"]["alternatives"]
        .as_array_mut()
        .unwrap()
        .push(json!({"arity":0,"slots":[],"handler":{"address":900},"aliases":[{"text":"press"}]}));
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        r#"{"goals":[{"id":"done","reach":"global:6=2"},{"id":"loss","never":"pc=321"}]}"#,
    )?;
    let path = file.path().to_str().unwrap();
    assert_eq!(
        crate::plan::solve(&story, &ir.to_string(), path, 3, 1, 3)?,
        ["press", "rest", "rest"]
    );

    let spec = Spec::load(path, &story, Some(1))?;
    let mut probe = goal::boot(&story, 1)?;
    let mut model = load(&ir.to_string(), &mut probe, &spec)?;
    model
        .rules
        .iter_mut()
        .find(|r| r.command == "press")
        .unwrap()
        .requires
        .push("global:9=1".into());
    model.rules.push(Rule {
        command: "unlock".into(),
        requires: vec![],
        effects: vec!["global:9=1".into()],
    });
    let index = Index::compile(&probe, model)?;
    let candidates = |vm: &Vm| {
        index.candidates(
            vm,
            &[&Leaf::Global(6, goal::Compare::Eq, 2)],
            8,
            true,
            &mut false,
        )
    };
    for _ in 0..2 {
        let ids = candidates(&vm);
        assert_eq!(ids.len(), 1);
        assert_eq!(index.commands[ids[0]], "unlock");
        vm.line("pause")?;
        vm.run(&BTreeSet::new())?;
    }
    assert!(candidates(&vm).is_empty());

    ir["routines"][3]["instructions"][4]["guards"] = json!([{"pc":603,"when":true}]);
    let mut probe = goal::boot(&story, 1)?;
    let model = load(&ir.to_string(), &mut probe, &spec)?;
    let index = Index::compile(&probe, model)?;
    let next = |vm: &Vm| {
        index.candidates(
            vm,
            &[&Leaf::Global(6, goal::Compare::Eq, 2)],
            8,
            true,
            &mut false,
        )
    };
    assert_eq!(index.commands[next(&probe)[0]], "rest");
    assert!(next(&vm).is_empty());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn shorter_route_spends_the_countdown_before_the_safeguard() -> Result<()> {
    use crate::plan::Index;
    let story = fs::read("target/scheduled.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let base = goal::global(vm.memory(), 3) as usize;
    let packed = objects::word(vm.memory(), base + 14);
    let mut ir: Value = serde_json::from_str(include_str!("../../../tests/plans/timer.json"))?;
    ir["dictionary"] = json!([]);
    ir["story"] = json!({"sha256":vm.game.program.story().sha256()});
    ir["routines"][3] = json!({"id":u32::from(packed)*2,"instructions":[
        {"pc":601,"op":"je","operands":[{"variable":25},{"small":1}]},
        {"pc":605,"op":"je","operands":[{"variable":26},{"small":1}]},
        {"pc":609,"guards":[{"pc":601,"when":true},{"pc":605,"when":false}]}
    ]});
    for (address, word, cost) in [
        (700, "rush", 6),
        (710, "fetch", 1),
        (720, "fit", 1),
        (730, "secure", 1),
    ] {
        ir["syntax"]["alternatives"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "arity":0,"aliases":[{"text":word}],"handler":{"address":address}
            }));
        ir["routines"].as_array_mut().unwrap().push(json!({"id":address,"instructions":[
            {"pc":address+1,"effects":[{"kind":"variable","variable":{"small":21},"value":{"small":cost}}]}
        ]}));
    }
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        r#"{"goals":[{"id":"secured","reach":"global:10=1"},{"id":"loss","never":{"any":["pc=261","death"]}}]}"#,
    )?;
    let spec = Spec::load(file.path().to_str().unwrap(), &story, Some(1))?;
    let mut probe = goal::boot(&story, 1)?;
    let mut model = load(&ir.to_string(), &mut probe, &spec)?;
    model
        .rules
        .extend(serde_json::from_value::<Vec<Rule>>(json!([
            {"command":"rush","requires":[],"effects":["global:11=1"]},
            {"command":"fetch","requires":[],"effects":["global:12=1"]},
            {"command":"fit","requires":["global:12=1"],"effects":["global:11=1"]},
            {"command":"secure","requires":["global:11=1"],"effects":["global:10=1"]}
        ]))?);
    let index = Index::compile(&probe, model)?;
    let mut route = vec![];
    for expected in ["fetch", "fit", "secure"] {
        let ids = index.candidates(
            &vm,
            &[&Leaf::Global(10, goal::Compare::Eq, 1)],
            3 - route.len(),
            true,
            &mut false,
        );
        assert_eq!(ids.len(), 1);
        let command = &index.commands[ids[0]];
        assert_eq!(command, expected);
        vm.line(command)?;
        vm.run(&BTreeSet::new())?;
        route.push(command.clone());
    }
    assert!(spec.judge(&story, &route)?.passed);
    let rush = spec.judge(&story, &["rush".into(), "secure".into()])?;
    assert!(!rush.passed);
    assert_eq!(rush.report["goals"][0]["passed"], true);
    assert_eq!(rush.report["goals"][1]["passed"], false);
    assert!(
        Spec::load("death", &story, Some(1))?
            .judge(&story, &["rush".into()])?
            .passed
    );
    Ok(())
}

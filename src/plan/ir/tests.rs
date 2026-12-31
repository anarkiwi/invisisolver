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

fn mailbox_fixture() -> Result<(Vec<u8>, Value)> {
    let story = fs::read("target/zork1.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let find = |name| objects::resolve(name, &vm);
    let item = find("leaflet")?;
    let holder = find("small mailbox")?;
    let ir = json!({
        "schema":[1,4],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":22830,"candidates":[{"routine":22830,"action":[102],"direct":[88],"indirect":[158],"actor":[146],
            "stages":[{"pc":22957,"sources":[{"phase":"actor"}]}]}]},
        "objects":[{"id":item,"properties":[{"id":18,"data":[0,1]}]},{"id":holder,"properties":[{"id":18,"data":[0,2]}]}],
        "dictionary":[{"address":1,"text":"leaflet","data":[128]},{"address":2,"text":"mailbox","data":[128]}],
        "syntax":{"alternatives":[
            {"action":96,"arity":1,"slots":[{}],"aliases":[{"text":"get"}],"handler":{"address":6}},
            {"action":46,"arity":1,"slots":[{}],"aliases":[{"text":"open"}],"handler":{"address":7}}]},
        "routines":[{"id":6,"instructions":[{"call":{"targets":[8]}}]},
            {"id":7,"instructions":[{"effects":[{"kind":"attribute","object":{"variable":88},"attribute":{"small":11},"value":true}]}]},
            {"id":8,"instructions":[
            {"pc":11,"op":"get_parent","operands":[{"variable":88}]},
            {"pc":12,"op":"test_attr","operands":[{},{"small":18}],"origins":[[{"result":11}]]},
            {"pc":13,"op":"test_attr","operands":[{},{"small":11}],"origins":[[{"result":11}]],
             "guards":[{"pc":12,"when":true}],"branch":{"to":"rfalse","when":false}},
            {"effects":[{"kind":"move","object":{"variable":88},"parent":{"variable":146}}]}]},
            {"id":22830,"entry":22845}]
    });
    Ok((story, ir))
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_uses_parent_test_and_replays() -> Result<()> {
    let (story, mut ir) = mailbox_fixture()?;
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
    ir["schema"] = json!([1, 3]);
    assert!(solve(&ir).unwrap_err().to_string().contains("schema"));
    ir["schema"] = json!([2, 0]);
    assert!(solve(&ir).unwrap_err().to_string().contains("schema"));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn refused_pickup_discovers_the_hidden_container_guard() -> Result<()> {
    use crate::oracle::scaffold::{Mode, solve};
    let (story, mut ir) = mailbox_fixture()?;
    ir["routines"][2]["instructions"]
        .as_array_mut()
        .unwrap()
        .drain(..3);
    let goal = "in=leaflet:cretin";
    let oracle = json!({"version":2,"story_sha256":ir["story"]["sha256"],
        "milestones":[{"id":"take","reach":goal}],"require":"take","win":goal});
    let run = |ir: &Value, mode, budget| {
        solve(
            &story,
            &ir.to_string(),
            &oracle.to_string(),
            3,
            1,
            budget,
            mode,
        )
    };
    assert_eq!(run(&ir, Mode::Causal, 3)?["passed"], false);
    assert_eq!(run(&ir, Mode::Destination, 2)?["passed"], false);
    let repaired = run(&ir, Mode::Destination, 3)?;
    assert_eq!(repaired["passed"], true, "{repaired}");
    assert_eq!(repaired["executed"], 3);
    assert_eq!(
        repaired["inputs"],
        json!(["get leaflet", "open mailbox", "get leaflet"])
    );
    assert_eq!(repaired["search"]["parser"]["undispatched"], 1);
    assert_eq!(repaired["search"]["parser"]["matched"], 2);
    assert_eq!(repaired["search"]["recovery"]["opened"], 1);
    let gate = "/search/parser/unresolved/get leaflet/prerequisites/set=#230,11";
    assert_eq!(repaired.pointer(gate), Some(&json!([])));

    ir["dispatch"]["candidates"][0]["stages"][0]["sources"] =
        json!([{"phase":"direct","property":9}]);
    ir["objects"][1]["fields"] = json!([{"property":9,"candidate_routine":9}]);
    ir["routines"].as_array_mut().unwrap().push(json!({"id":9,"instructions":[
        {"pc":91,"op":"je","operands":[{"variable":102},{"small":46}]},
        {"pc":92,"op":"jin","operands":[{"small":76},{"small":44}]},
        {"pc":93,"guards":[{"pc":91,"when":true},{"pc":92,"when":true}],
         "effects":[{"kind":"attribute","object":{"small":230},"attribute":{"small":11},"value":true}]}
    ]}));
    let guarded = run(&ir, Mode::Destination, 3)?;
    assert_eq!(
        guarded.pointer(gate),
        Some(&json!(["in=#76:#44"])),
        "{guarded}"
    );
    assert_eq!(guarded["passed"], false);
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
        "schema":[1,4],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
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
    ir["effect_paths"]["contexts"][0]["routine"] = json!(u32::from(packed) * 2);
    ir["effect_paths"]["contexts"][0]["sites"] = json!([{"pc":607}]);
    ir["effect_paths"]["queues"][0]["registrations"][0]["packed"] = json!(packed);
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
    let mut model = from_ir(&ir, &mut probe, &spec, false)?;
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
    let model = from_ir(&ir, &mut probe, &spec, false)?;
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
    ir["effect_paths"]["contexts"][0]["routine"] = json!(u32::from(packed) * 2);
    ir["effect_paths"]["contexts"][0]["sites"] = json!([{"pc":609}]);
    ir["effect_paths"]["queues"][0]["registrations"][0]["packed"] = json!(packed);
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
    let mut model = from_ir(&ir, &mut probe, &spec, false)?;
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

#[test]
#[ignore = "requires fixtures"]
fn addressed_round_trip_uses_live_containment_and_door_state() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let vm = goal::boot(&story, 1)?;
    let id = |name| objects::resolve(name, &vm).unwrap();
    let (hub, hall, vault, ada, hatch) =
        (id("Hub"), id("Hall"), id("Vault"), id("Ada"), id("hatch"));
    let mut ir = json!({
        "schema":[1,4],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":1,"candidates":[{"routine":1,"actor":[19],"direct":[20],"indirect":[21]}]},
        "dictionary":[],"objects":[],
        "exits":{"directions":[{"number":1,"words":["east"]},{"number":2,"words":["north"]},
            {"number":3,"words":["south"]},{"number":4,"words":["west"]}],
            "exits":[{"object":hub,"to":hall,"direction":1,"kind":"to"},
              {"object":hall,"to":vault,"direction":2,"kind":"attribute","attribute":{"object":hatch,"number":1,"set":true}},
              {"object":vault,"to":hall,"direction":3,"kind":"to"},{"object":hall,"to":hub,"direction":4,"kind":"to"}]},
        "syntax":{"alternatives":[
            {"arity":1,"slots":[{}],"aliases":[{"text":"take"}],"handler":{"address":6}},
            {"arity":1,"slots":[{}],"aliases":[{"text":"open"}],"handler":{"address":7}},
            {"arity":2,"slots":[{},{"preposition":1,"aliases":[{"text":"in"}]}],"aliases":[{"text":"put"}],"handler":{"address":8}}]},
        "routines":[{"id":1,"instructions":[]},
            {"id":6,"instructions":[
                {"pc":10,"op":"je","operands":[{"variable":19},{"small":ada}]},
                {"pc":11,"op":"get_parent","operands":[{"variable":20}]},
                {"pc":12,"op":"test_attr","operands":[{},{"small":0}],"origins":[[{"result":11}]]},
                {"pc":13,"op":"test_attr","operands":[{},{"small":1}],"origins":[[{"result":11}]],
                    "guards":[{"pc":12,"when":true}],"branch":{"to":"rfalse","when":false}},
                {"guards":[{"pc":10,"when":true}],"effects":[{"kind":"move","object":{"variable":20},"parent":{"variable":19}}]}]},
            {"id":7,"instructions":[{"effects":[{"kind":"attribute","object":{"variable":20},"attribute":{"small":1},"value":true}]}]},
            {"id":8,"instructions":[{"effects":[{"kind":"move","object":{"variable":20},"parent":{"variable":21}}]}]}]
    });
    for (i, name) in ["Ada", "hatch", "box", "chest", "pouch", "coin"]
        .iter()
        .enumerate()
    {
        ir["dictionary"]
            .as_array_mut()
            .unwrap()
            .push(json!({"address":i+1,"text":name.to_lowercase()}));
        ir["objects"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":id(name),"name":name,"properties":[{"data":[0,i+1]}]}));
    }
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        r#"{"goals":[{"id":"deliver","final":{"all":["in=Ada:Hub","in=player:Hub","in=coin:box"]}}]}"#,
    )?;
    let plan = |data: &Value, depth| {
        crate::plan::solve(
            &story,
            &data.to_string(),
            file.path().to_str().unwrap(),
            depth,
            1,
            10,
        )
    };
    assert_eq!(
        plan(&ir, 10)?,
        [
            "ada, east",
            "ada, open hatch",
            "ada, north",
            "ada, open chest",
            "ada, open pouch",
            "ada, take coin",
            "ada, south",
            "ada, west",
            "ada, open box",
            "ada, put coin in box"
        ]
    );
    assert!(plan(&ir, 9).is_err());
    let arrival = json!({"version":2,"story_sha256":vm.game.program.story().sha256(),
    "win":"in=Ada:Vault","require":"arrive","milestones":[
        {"id":"arrive","reach":"in=Ada:Vault"}
    ]});
    use crate::oracle::scaffold::{Mode, solve};
    let navigate = |ir: &Value, budget, mode| {
        solve(
            &story,
            &ir.to_string(),
            &arrival.to_string(),
            4,
            1,
            budget,
            mode,
        )
    };
    let mut redirected = ir.clone();
    redirected["exits"]["exits"][0]["to"] = json!(vault);
    let mut terminal = arrival.clone();
    terminal["win"] = json!("in=Ada:Hall");
    terminal["milestones"][0]["reach"] = json!({"not":"death"});
    let explore = |mode| {
        solve(
            &story,
            &redirected.to_string(),
            &terminal.to_string(),
            1,
            1,
            2,
            mode,
        )
    };
    assert_eq!(explore(Mode::Destination)?["executed"], 0);
    let result = explore(Mode::Explore)?;
    assert_eq!(result["inputs"], json!(["ada, east"]));
    assert_eq!(result["verdict"]["win"], true);
    assert_eq!(result["search"]["exploration"]["local_offers"], 2);
    assert_eq!(result["search"]["navigation"]["verified_steps"], 0);
    let known = navigate(&ir, 3, Mode::Destination)?;
    assert_eq!(
        known["inputs"],
        json!(["ada, east", "ada, open hatch", "ada, north"])
    );
    let stats = &known["search"]["navigation"];
    assert_eq!(stats["gates_resolved"], 1);
    assert_eq!(stats["verified_steps"], 2);
    assert_eq!(stats["arrivals"], 1);
    assert_eq!(stats["continuations"], 2);
    let mut shortcut = ir.clone();
    shortcut["exits"]["exits"]
        .as_array_mut()
        .unwrap()
        .push(json!({"object":hub,"direction":4,"to":vault,"kind":"to"}));
    let detour = navigate(&shortcut, 4, Mode::Destination)?;
    assert_eq!(
        detour["inputs"],
        json!(["ada, west", "ada, east", "ada, open hatch", "ada, north"]),
        "{detour}"
    );
    assert_eq!(detour["search"]["navigation"]["failed_steps"], 1);
    let mut incomplete = ir.clone();
    let exits = &mut incomplete["exits"]["exits"];
    exits[2]["kind"] = json!("attribute");
    exits[2]["attribute"] = exits[1]["attribute"].clone();
    exits[1] = json!({"object":hall,"to":vault,"direction":2,"kind":"to"});
    assert_eq!(navigate(&incomplete, 4, Mode::Causal)?["passed"], false);
    let limited = navigate(&incomplete, 3, Mode::Destination)?;
    assert_eq!(limited["passed"], false);
    assert_eq!(limited["executed"], 3);
    let learned = navigate(&incomplete, 4, Mode::Destination)?;
    assert_eq!(
        learned["inputs"],
        json!(["ada, east", "ada, north", "ada, open hatch", "ada, north"]),
        "{learned}"
    );
    assert_eq!(learned["search"]["navigation"]["observed_gates"], 1);
    assert_eq!(learned["search"]["navigation"]["failed_steps"], 1);
    assert_eq!(learned["verdict"]["met_at"]["arrive"], 4);
    let graph = derive(&story, &ir.to_string())?;
    let coin = id("coin");
    let box_id = id("box");
    let transfers = rows(&graph["rules"])
        .iter()
        .find(|r| r["transfer"]["actor"] == ada)
        .unwrap();
    assert!(
        rows(&transfers["transfer"]["items"])
            .iter()
            .any(|i| *i == coin)
    );
    assert_eq!(
        transfers["transfer"]["destinations"][box_id.to_string()],
        format!("set=#{box_id},1")
    );
    let oracle = json!({"version":1,"story_sha256":vm.game.program.story().sha256(),"win":"in=coin:box",
    "require":["delivery"],"milestones":[
        {"id":"take","reach":"in=coin:Ada"},
        {"id":"open","reach":"set=box,1"},
        {"id":"delivery","reach":"within=coin:box","after":["open","take"]}
    ]});
    let report = crate::oracle::compare(&story, &oracle.to_string(), &graph.to_string())?;
    assert_eq!(
        report["matched"],
        json!([["open", "delivery"], ["take", "delivery"]])
    );
    ir["syntax"]["alternatives"].as_array_mut().unwrap().push(json!({
        "arity":1,"slots":[{"search_flags":["HELD","HAVE"]}],"aliases":[{"text":"drop"}],"handler":{"address":9}
    }));
    ir["routines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":9,"instructions":[
            {"op":"get_parent","pc":90,"operands":[{"variable":19}]},
            {"op":"insert_obj","operands":[{"variable":20},{}],"origins":[[],[{"result":90}]]}
        ]}));
    let unload = json!({"version":2,"story_sha256":vm.game.program.story().sha256(),"win":"in=coin:Vault",
    "require":"empty","milestones":[
        {"id":"take","reach":"in=coin:Ada"},
        {"id":"empty","reach":"contents:Ada=0","rising":true,"after":["take"]}
    ]});
    let result = crate::oracle::scaffold::solve(
        &story,
        &ir.to_string(),
        &unload.to_string(),
        7,
        1,
        7,
        crate::oracle::scaffold::Mode::Causal,
    )?;
    assert_eq!(result["inputs"][6], "ada, drop coin", "{result}");
    assert_eq!(result["passed"], true);
    ir["dispatch"]["candidates"][0]["actor"] = json!([19, 22]);
    assert!(plan(&ir, 10).is_err());
    Ok(())
}

#[test]
fn room_interception_is_specific_to_the_actor_direction_and_dispatch_phase() {
    let mut ir = json!({
        "objects":[{"id":5,"fields":[{"property":9,"candidate_routine":4}]}],
        "exits":{"readers":[{"at":21,"routine":20}]},
        "syntax":{"alternatives":[{"action":7,"handler":{"address":20}}]},
        "dispatcher":{"routine":1,"actor":[19],"action":[22],"direct":[20],
            "stages":[{"pc":13,"sources":[{"phase":"room","property":9}]}]},
        "calls":[{"pc":13,"call":{"arguments":[{"small":1}]}}],
        "room":[]
    });
    let mut guards = vec![];
    for (var, value) in [(1, 1), (19, 3), (22, 7), (20, 10)] {
        guards.push(json!({"pc":var,"when":true}));
        ir["room"]
            .as_array_mut()
            .unwrap()
            .push(json!({"pc":var,"op":"je",
            "operands":[{"variable":var},{"small":value}],"branch":{"when":false,"to":"rfalse"}}));
    }
    ir["room"]
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"rtrue","guards":guards}));
    let blocked = |ir: &Value, direction| {
        let code = Code {
            ir,
            dispatcher: &ir["dispatcher"],
            bodies: HashMap::from([(1, rows(&ir["calls"])), (4, rows(&ir["room"]))]),
        };
        world::interception(
            &code,
            &json!({"object":5,"reader":21,"direction":direction}),
        )
    };
    assert_eq!(blocked(&ir, 10), Some(3));
    assert_eq!(blocked(&ir, 11), None);
    ir["calls"][0]["call"]["arguments"][0]["small"] = json!(2);
    assert_eq!(blocked(&ir, 10), None);
}

#[test]
#[ignore = "requires fixtures"]
fn exit_callback_regresses_through_nonzero_and_attribute_tests() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let vm = goal::boot(&story, 1)?;
    let hall = objects::resolve("Hall", &vm)?;
    let hatch = objects::resolve("hatch", &vm)?;
    let coin = objects::resolve("coin", &vm)?;
    let mut ir = json!({"schema":[1,4],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":1,"candidates":[{"routine":1,"action":[21]}]},
        "objects":[{"id":hall,"name":"Hall"}],"dictionary":[],
        "exits":{"directions":[{"number":3,"words":["east"]}],"exits":[
            {"object":1,"direction":3,"kind":"routine","routine":7,"returns":[hall]}]},
        "routines":[{"id":7,"instructions":[
            {"pc":1,"op":"jz","operands":[{"variable":22}]},
            {"pc":2,"op":"test_attr","operands":[{"small":hatch},{"small":1}]},
            {"pc":3,"op":"je","operands":[{"variable":21},{"small":1}]},
            {"pc":4,"op":"ret","operands":[{"small":hall}],
             "guards":[{"pc":1,"when":false},{"pc":2,"when":true},{"pc":3,"when":true}]},
            {"pc":5,"op":"ret","operands":[{"small":99}]},
            {"pc":6,"op":"remove_obj","effects":[{"kind":"move","object":{"small":coin},"parent":{"small":0}}]},
            {"pc":7,"op":"store","effects":[{"kind":"variable","variable":{"small":23},"value":{"large":65535}}]},
            {"pc":8,"op":"store","effects":[{"kind":"variable","variable":{"small":23},"value":{"variable":2}}]}
        ]}]
    });
    let graph = derive(&story, &ir.to_string())?;
    assert_eq!(graph["unresolved_writes"], 1);
    let rules = rows(&graph["rules"]);
    assert_eq!(rules.len(), 3);
    assert_eq!(
        rules[0]["requires"],
        json!(["global:6!=0", format!("set=#{hatch},1"), "global:0=1"])
    );
    assert_eq!(rules[0]["effects"][1], "room=Hall");
    assert_eq!(rules[1]["effects"][0], format!("out=#{coin}"));
    assert_eq!(rules[2]["effects"][0], "global:7=-1");
    ir["exits"]["exits"][0] =
        json!({"object":1,"direction":3,"kind":"global","global":22,"to":hall});
    let direct = derive(&story, &ir.to_string())?;
    assert_eq!(
        direct["rules"][0]["requires"],
        json!(["global:0=1", "global:6!=0"])
    );
    ir["exits"]["exits"][0] =
        json!({"object":1,"direction":3,"kind":"routine","routine":7,"returns":[hall]});
    ir["routines"][0]["instructions"][0]["origins"] = json!([[{"result":7}]]);
    let graph = derive(&story, &ir.to_string())?;
    assert_eq!(rows(&graph["rules"][0]["requires"]).len(), 2);
    ir["dispatch"]["perform"] = Value::Null;
    let graph = derive(&story, &ir.to_string())?;
    assert!(graph["dispatcher"].is_null());
    assert_eq!(graph["rules"][1]["effects"][0], format!("out=#{coin}"));
    assert!(super::super::solve(&story, &ir.to_string(), "room=Hall", 1, 1, 1).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn route_through_callback_checks_live_actor_and_local_writer() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let find = |name| objects::resolve(name, &vm);
    let (hub, hall, vault, player, coin) = (
        find("Hub")?,
        find("Hall")?,
        find("Vault")?,
        find("player")?,
        find("coin")?,
    );
    let ir = json!({
        "objects":[{"id":hall,"name":"Hall"},{"id":vault,"name":"Vault"}],
        "exits":{"directions":[{"number":1,"words":["east"]},{"number":2,"words":["north"]}],
            "exits":[{"object":hub,"direction":1,"kind":"routine","routine":7,"returns":[hall]},
                     {"object":hall,"direction":2,"kind":"routine","routine":8,"returns":[vault]}]},
        "gate":[
            {"pc":1,"op":"jz","operands":[{"variable":17}]},
            {"pc":2,"op":"ret","operands":[{"small":hall}],"guards":[{"pc":1,"when":false}]}
        ],
        "carry":[
            {"pc":3,"op":"get_child","operands":[{"variable":19}]},
            {"pc":4,"op":"jin","operands":[{"small":coin},{"variable":19}]},
            {"pc":5,"op":"ret","operands":[{"small":vault}],"guards":[{"pc":3,"when":true},{"pc":4,"when":true}]}
        ]
    });
    let dispatcher = json!({"actor":[19],"direct":[20]});
    let code = Code {
        ir: &ir,
        dispatcher: &dispatcher,
        bodies: HashMap::from([(7, rows(&ir["gate"])), (8, rows(&ir["carry"]))]),
    };
    let mut rules = vec![];
    let mut world = code.exits(&mut rules);
    let writer = |id| Rule {
        command: format!("enable {id}"),
        requires: vec![format!("global:0={id}"), "global:1=0".into()],
        effects: vec!["global:1=1".into()],
    };
    world.bind_returns(&code, &vm, &mut rules, &[writer(hall), writer(hub)])?;
    assert!(rules[1].requires.contains(&format!("in=#{coin}:#{player}")));
    world.bind(&code, &vm, &BTreeSet::new());
    let mut words = vec![];
    world.compile(&mut |word| {
        words.push(word);
        Ok(words.len() - 1)
    })?;
    let route = |name: &str, left| world.routes(vm.memory(), &Leaf::Room(name.into()), left);
    assert!(route("Hall", 1).is_empty());
    let path = route("Hall", 2);
    assert_eq!(
        path[0]
            .iter()
            .map(|&id| words[id].clone())
            .collect::<Vec<_>>(),
        [format!("enable {hub}"), "east".into()]
    );
    assert!(route("Vault", 3).is_empty());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn carried_activation_and_removal_follow_value_origins() -> Result<()> {
    let story = fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let player = objects::resolve("player", &vm)?;
    let box_id = objects::resolve("box", &vm)?;
    let chest = objects::resolve("chest", &vm)?;
    let ir = json!({
        "objects":[
            {"id":box_id,"name":"box","properties":[{"data":[0,1]}]},
            {"id":chest,"name":"chest","properties":[{"data":[0,2]}]}
        ],
        "dictionary":[{"address":1,"text":"box"},{"address":2,"text":"chest"}],
        "syntax":{"alternatives":[
            {"arity":1,"handler":{"address":1},"slots":[{"find":0}],"aliases":[{"text":"open"}]},
            {"arity":2,"handler":{"address":4},"slots":[{},{"preposition":1,"aliases":[{"text":"with"}]}],"aliases":[{"text":"remove"}]}
        ]},
        "bodies":[
          [{"op":"set_attr","operands":[{"variable":20},{"small":1}],"effects":[{"kind":"attribute","object":{"variable":20},"attribute":{"small":1},"value":true}]},
           {"store":23,"call":{"arguments":[{"variable":16}],"targets":[2]}}],
          [{"op":"test_attr","operands":[{"variable":1},{"small":1}]}],
          [{"pc":10,"store":23,"call":{"arguments":[{"variable":16}],"targets":[2]}},
           {"pc":11,"op":"jz","origins":[[{"result":10}]]},{"op":"random","guards":[{"pc":11,"when":true}]}],
          [{"pc":20,"op":"jin","operands":[{"variable":21},{"variable":19}]},
           {"pc":21,"op":"test_attr","operands":[{"variable":20},{"small":0}]},
           {"pc":22,"op":"test_attr","operands":[{"variable":21},{"small":0}]},
           {"call":{"targets":[5]},"guards":[{"pc":20,"when":true},{"pc":21,"when":true},{"pc":22,"when":true}]}],
          [{"call":{"targets":[6]},"origins":[[],[{"variable":20}]]}],
          [{"op":"remove_obj","origins":[[{"variable":1}]]}]
        ]
    });
    let dispatcher = json!({"actor":[19],"direct":[20],"indirect":[21]});
    let code = Code {
        ir: &ir,
        dispatcher: &dispatcher,
        bodies: rows(&ir["bodies"])
            .iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, rows(b)))
            .collect(),
    };
    let mut rules = vec![];
    let spec = Spec::grounding(1, &BTreeSet::new(), None);
    let safe = safety::derive(&code, &vm, &spec, &mut rules, true);
    assert!(
        safe.activations
            .contains(&(Leaf::Parent(box_id, player), Leaf::Flag(box_id, 1, true)))
    );
    assert!(rules.iter().any(
        |r| r.command == "open box" && r.requires.contains(&format!("in=#{box_id}:#{player}"))
    ));
    handlers::removals(&code, &vm, &BTreeSet::from([chest]), &mut rules);
    assert!(rules.iter().any(|r| r.command == "remove chest with box"
        && r.effects == [format!("out=#{chest}")]
        && r.requires.contains(&format!("here=#{chest}"))
        && r.requires.contains(&format!("in=#{box_id}:#{player}"))));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn room_redirect_requires_a_bypass_until_the_item_is_held() -> Result<()> {
    let (story, mut ir) = mailbox_fixture()?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let id = |name| objects::resolve(name, &vm);
    let who = id("cretin")?;
    let item = id("leaflet")?;
    let cargo = id("kitchen table")?;
    let room = objects::parent(vm.memory(), cargo);
    ir["dispatch"]["candidates"][0]["stages"][0]["sources"] =
        json!([{"phase":"room","property":17}]);
    ir["exits"] = json!({"exits":[{"object":room}]});
    ir["objects"].as_array_mut().unwrap().push(json!({"id":room,
        "fields":[{"property":17,"candidate_routine":10}]}));
    ir["routines"].as_array_mut().unwrap().extend([
        json!({"id":10,"instructions":[
            {"pc":20,"op":"get_parent","operands":[{"small":item}]},
            {"pc":21,"op":"je","operands":[{},{"variable":146},{"variable":16}],
             "origins":[[{"result":20}]], "branch":{"when":true,"to":"rfalse"}},
            {"pc":22,"guards":[{"pc":21,"when":false}],"call":{"targets":[11]}}
        ]}),
        json!({"id":11,"instructions":[{"effects":[{"kind":"move","object":{"variable":146}}]}]}),
    ]);
    let bind = |ir: &Value| -> Result<_> {
        let mut safety = Safety::default();
        let mut targets = BTreeSet::from([(cargo, who)]);
        safety.bind_arrivals(&decode(ir, &vm)?, &vm, &mut targets);
        Ok((safety, targets))
    };
    let (safety, targets) = bind(&ir)?;
    assert!(targets.contains(&(item, who)));
    let goal = Leaf::Parent(cargo, who);
    assert!(safety.approach(&vm, &goal).is_none());
    let visited = BTreeSet::from([22]);
    safety.observe_arrival(&goal::View {
        vm: &vm,
        text: "",
        visited: &visited,
        ended: false,
    });
    assert_eq!(safety.approach(&vm, &goal), Some(&Leaf::Parent(item, who)));
    ir["routines"].as_array_mut().unwrap().last_mut().unwrap()["instructions"][0] =
        json!({"call":{"targets":[11]}});
    assert!(!bind(&ir)?.1.contains(&(item, who)));
    for input in ["open mailbox", "get leaflet"] {
        vm.line(input)?;
        vm.run(&BTreeSet::new())?;
    }
    assert!(safety.approach(&vm, &goal).is_none());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_gate_only_relaxes_the_actor_scan_on_departure() -> Result<()> {
    let (story, mut ir) = mailbox_fixture()?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let from = goal::global(vm.memory(), 0) as u16;
    let to = objects::resolve("North of House", &vm)?;
    let gate = (17..=255u8)
        .find(|&v| goal::global(vm.memory(), v - 16) == 0)
        .unwrap();
    ir["dispatch"]["candidates"][0]["stages"][0]["sources"] =
        json!([{"phase":"room","property":17}]);
    ir["objects"].as_array_mut().unwrap().push(json!({"id":from,
        "fields":[{"property":17,"candidate_routine":10}]}));
    ir["exits"] = json!({"directions":[{"number":1,"words":["north"]}],
        "exits":[{"object":from,"direction":1,"to":to,"kind":"global","global":gate}]});
    ir["routines"].as_array_mut().unwrap().push(json!({"id":10,"instructions":[
        {"pc":13,"op":"get_child","operands":[{"variable":146}]},
        {"pc":14,"op":"store","operands":[{"small":gate},{"small":1}]},
        {"pc":15,"op":"jz","origins":[[{"result":13}]]},
        {"pc":16,"op":"store","operands":[{"small":gate},{"small":0}],"guards":[{"pc":15,"when":false}]}
    ]}));
    let bind = |ir: &Value| -> Result<World> {
        let code = decode(ir, &vm)?;
        let mut rules = vec![];
        let mut world = code.exits(&mut rules);
        world.bind_returns(&code, &vm, &mut rules, &[])?;
        world.bind(&code, &vm, &BTreeSet::new());
        world.compile(&mut |_| Ok(0))?;
        Ok(world)
    };
    let goal = Leaf::Global(0, goal::Compare::Eq, to as i16);
    let mut world = bind(&ir)?;
    assert!(world.routes(vm.memory(), &goal, 1).is_empty());
    world.enable_navigation();
    assert_eq!(world.routes(vm.memory(), &goal, 1), [vec![0]]);
    ir["routines"].as_array_mut().unwrap().last_mut().unwrap()["instructions"][0]["operands"][0]
        ["variable"] = json!(88);
    let mut other = bind(&ir)?;
    other.enable_navigation();
    assert!(other.routes(vm.memory(), &goal, 1).is_empty());
    let before = vm.state();
    assert!(!world.entered_unladen(&vm, &before));
    vm.line("north")?;
    vm.run(&Default::default())?;
    assert!(world.entered_unladen(&vm, &before));
    assert!(!other.entered_unladen(&vm, &before));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn outcome_requires_the_matching_nullary_action_and_room() -> Result<()> {
    let (story, mut ir) = mailbox_fixture()?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let from = goal::global(vm.memory(), 0) as u16;
    let room = objects::resolve("North of House", &vm)?;
    ir["dispatch"]["candidates"][0]["stages"][0]["sources"] =
        json!([{"phase":"room","property":17}]);
    ir["objects"].as_array_mut().unwrap().push(json!({"id":room,
        "fields":[{"property":17,"candidate_routine":10}]}));
    ir["exits"] = json!({"directions":[{"number":1,"words":["north"]}],
        "exits":[{"object":from,"direction":1,"to":room,"kind":"to"}]});
    ir["syntax"]["alternatives"] = json!([
        {"arity":1,"action":90,"aliases":[{"text":"drop"}]},
        {"arity":0,"action":91,"aliases":[{"text":"look"}]}]);
    ir["routines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":10,"instructions":[
            {"op":"je","operands":[{"variable":102},{"small":90}],"branch":{"when":true,"to":14}},
            {"op":"je","operands":[{"variable":102},{"small":91}],"branch":{"when":true,"to":15}}
        ]}));
    let code = decode(&ir, &vm)?;
    let mut world = code.exits(&mut vec![]);
    world.bind(&code, &vm, &BTreeSet::new());
    world.bind_outcomes(&code, &BTreeSet::from([14, 15]));
    let mut words = vec![];
    world.compile(&mut |s| {
        words.push(s);
        Ok(words.len() - 1)
    })?;
    let actions = |vm: &Vm, left| {
        world
            .outcomes(vm.memory(), left)
            .into_iter()
            .map(|id| words[id].as_str())
            .collect::<Vec<_>>()
    };
    assert!(actions(&vm, 1).is_empty());
    assert_eq!(actions(&vm, 2), ["north"]);
    vm.line("north")?;
    vm.run(&BTreeSet::new())?;
    assert_eq!(actions(&vm, 1), ["look"]);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn outcome_substitution_requires_a_refused_activation_and_a_carried_equivalent() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(
        &mut vm,
        &["n", "e", "open window", "w", "w", "get sword", "get lamp"].map(String::from),
    )?;
    let actor = objects::resolve("cretin", &vm)?;
    let item = objects::resolve("sword", &vm)?;
    let lamp = objects::resolve("brass lantern", &vm)?;
    let ir = json!({
        "dispatch":{"actor":[146],"action":[102],"direct":[88],"stages":[{"sources":[{"phase":"direct","property":17}]}]},
        "objects":[{"id":item,"fields":[{"property":17,"candidate_routine":4}]}],
        "syntax":{"alternatives":[{"arity":1,"action":9,"handler":{"address":1},"slots":[{"find":17}],"aliases":[{"text":"light"}]}]},
        "bodies":[
            [{"op":"set_attr","operands":[{"variable":88},{"small":19}]},
             {"store":23,"call":{"arguments":[{"variable":16}],"targets":[2]}}],
            [{"op":"test_attr","operands":[{"variable":1},{"small":19}]}],
            [{"pc":10,"store":23,"call":{"arguments":[{"variable":16}],"targets":[2]}},
             {"pc":11,"op":"jz","origins":[[{"result":10}]]},{"op":"random","guards":[{"pc":11,"when":true}]}],
            [{"pc":20,"op":"je","operands":[{"variable":102},{"small":9}]},
             {"pc":21,"op":"test_attr","operands":[{"small":item},{"small":3}]},
             {"op":"print_ret","guards":[{"pc":20,"when":true},{"pc":21,"when":true}]},
             {"op":"rfalse","guards":[{"pc":20,"when":true},{"pc":21,"when":false}]}]
        ]
    });
    let code = Code {
        ir: &ir,
        dispatcher: &ir["dispatch"],
        bodies: rows(&ir["bodies"])
            .iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, rows(b)))
            .collect(),
    };
    let spec = Spec::grounding(1, &BTreeSet::new(), None);
    let safe = safety::derive(&code, &vm, &spec, &mut vec![], true);
    let ordinary = safety::derive(&code, &vm, &spec, &mut vec![], false);
    let check = |vm: &Vm, expected| {
        let view = goal::View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        assert!(safe.disabled(&Leaf::Flag(item, 19, true), &view));
        assert_eq!(safe.substitute(&view).cloned(), expected);
        assert!(ordinary.substitute(&view).is_none());
    };
    check(&vm, None);
    vm.line("light lamp")?;
    vm.run(&BTreeSet::new())?;
    check(&vm, Some(Leaf::Parent(lamp, actor)));
    vm.line("drop lamp")?;
    vm.run(&BTreeSet::new())?;
    check(&vm, None);
    Ok(())
}

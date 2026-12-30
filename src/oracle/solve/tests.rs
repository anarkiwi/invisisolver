use super::*;

struct Case {
    story: Vec<u8>,
    ir: Value,
    oracle: Value,
    domain: Value,
}

impl Case {
    fn new(fixture: &str, player: &str, home: &str, objects: &[(&str, &str)]) -> Result<Self> {
        let story = fs::read(format!("target/{fixture}.z3"))?;
        let vm = goal::boot(&story, 1)?;
        let digest = vm.game.program.story().sha256();
        let mut ir = json!({
            "schema":[1,4],"version":3,"story":{"sha256":digest},
            "dispatch":{"perform":1,"candidates":[{"routine":1,"action":[23],"direct":[24],"indirect":[25]}]},
            "routines":[],"objects":[],"dictionary":[],"exits":{"extent":"partial"},
            "syntax":{"alternatives":[
                {"action":1,"arity":1,"aliases":[{"text":"get"}],"slots":[{}]},
                {"action":2,"arity":2,"aliases":[{"text":"put"}],"slots":[{},{"preposition":9,"aliases":[{"text":"in"}]}]},
                {"action":3,"arity":1,"aliases":[{"text":"drop"}],"slots":[{}]},
                {"action":4,"arity":1,"aliases":[{"text":"get"},{"text":"open"}],"slots":[{}]},
                {"action":5,"arity":1,"aliases":[{"text":"close"}],"slots":[{}]},
                {"action":6,"arity":1,"aliases":[{"text":"light"}],"slots":[{}]},
                {"action":7,"arity":1,"aliases":[{"text":"douse"}],"slots":[{}]},
                {"action":8,"arity":0,"aliases":[{"text":"wait"}],"slots":[]},
                {"action":9,"arity":0,"aliases":[{"text":"look"}],"slots":[]}
            ]}
        });
        for (i, &(name, word)) in objects.iter().enumerate() {
            let id = objects::resolve(name, &vm)?;
            ir["objects"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":id,"name":name,"properties":[{"data":[0,i+1]}]}));
            ir["dictionary"]
                .as_array_mut()
                .unwrap()
                .push(json!({"address":i+1,"text":word,"data":[128,1,0]}));
        }
        let oracle = json!({"version":2,"story_sha256":digest,"milestones":[],"require":"done","win":"ended"});
        let domain = json!({"player":player,"home":home,"equipment":[],"maintain":[],
            "actions":{"take":1,"put":2,"drop":3,"open":4,"close":5,"open_bit":11,"light":6,"douse":7,"lit_bit":19,"wait":8,"observe":9,"diversion":10},
            "trips":{"work":{"goals":["done"],"finish":true}},"methods":{}});
        Ok(Self {
            story,
            ir,
            oracle,
            domain,
        })
    }

    fn house() -> Result<Self> {
        let mut c = Self::new(
            "zork1",
            "cretin",
            "Living Room",
            &[
                ("kitchen window", "window"),
                ("trophy case", "case"),
                ("sword", "sword"),
                ("brass lantern", "lamp"),
            ],
        )?;
        c.oracle["milestones"] = json!([
            {"id":"done","reach":"in=sword:trophy case","live":true,"after":[{"earlier":"carry"},{"earlier":"case"}]},
            {"id":"case","reach":"set=trophy case,11","after":["inside"]},
            {"id":"carry","reach":"in=sword:cretin","after":["inside"]},
            {"id":"inside","reach":"room=Kitchen"}
        ]);
        c.oracle["win"] = json!({"all":["in=sword:trophy case","room=Living Room"]});
        c.domain["trips"] = json!({
            "arrival":{"goals":["inside"]},
            "deposit":{"goals":["case","carry","done"],"finish":true}
        });
        c.domain["methods"] = json!({
            "inside":{"needs":["set=kitchen window,11"],"at":"Kitchen"},
            "set=kitchen window,11":{"at":"Behind House"},
            "done":{"needs":["case","carry"]}
        });
        Ok(c)
    }

    fn run(&self, depth: usize, budget: usize) -> Result<Value> {
        solve(
            &self.story,
            &self.ir.to_string(),
            &self.oracle.to_string(),
            &self.domain.to_string(),
            depth,
            17,
            budget,
        )
    }
}

#[test]
#[ignore = "requires fixtures"]
fn expedition_probes_are_separate_from_committed_inputs() -> Result<()> {
    let c = Case::house()?;
    let result = c.run(8, 1024)?;
    assert_eq!(result["passed"], true, "{result}");
    assert!(result["blocked"].is_null());
    assert_eq!(result["seed"], 17);
    assert_eq!(result["expeditions"], json!(["arrival", "deposit"]));
    let inputs: Vec<String> = serde_json::from_value(result["inputs"].clone())?;
    assert_eq!(inputs.len(), 8);
    let probes = result["executed"].as_u64().unwrap() as usize;
    assert!(probes > inputs.len());
    assert_eq!(result["verdict"]["met_at"]["done"], inputs.len());
    assert_eq!(result["verdict"]["live_missing"], json!([]));
    let mut replay = goal::boot(&c.story, 17)?;
    crate::begin(&mut replay, &inputs)?;
    let id = |name| objects::resolve(name, &replay);
    assert_eq!(
        objects::parent(replay.memory(), id("sword")?),
        id("trophy case")?
    );
    assert!(objects::flag(replay.memory(), id("kitchen window")?, 11));
    assert!(objects::flag(replay.memory(), id("trophy case")?, 11));
    for (depth, budget) in [(7, probes), (8, probes - 1), (8, 0)] {
        let blocked = c.run(depth, budget)?;
        assert_eq!(blocked["passed"], false, "{blocked}");
        assert!(blocked["blocked"].is_string());
        assert!(blocked["executed"].as_u64().unwrap() <= budget as u64);
        assert!(blocked["inputs"].as_array().unwrap().len() <= depth);
        assert_eq!(blocked["verdict"]["passed"], false);
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn invalid_metadata_and_unschedulable_expeditions_are_rejected() -> Result<()> {
    let c = Case::house()?;
    for (path, invalid) in [
        ("/schema", json!([1, 3])),
        ("/story/sha256", json!("wrong")),
        ("/dispatch/perform", json!(99)),
    ] {
        let mut bad = c.ir.clone();
        *bad.pointer_mut(path).unwrap() = invalid;
        assert!(
            solve(
                &c.story,
                &bad.to_string(),
                &c.oracle.to_string(),
                &c.domain.to_string(),
                8,
                17,
                10
            )
            .is_err(),
            "{path}"
        );
    }
    let mut bad = c.domain.clone();
    bad["trips"]["arrival"]["after"] = json!(["deposit"]);
    assert!(
        solve(
            &c.story,
            &c.ir.to_string(),
            &c.oracle.to_string(),
            &bad.to_string(),
            8,
            17,
            10
        )
        .is_err()
    );
    let mut c = c;
    c.oracle["story_sha256"] = json!("wrong");
    assert!(c.run(8, 10).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn an_unverified_binding_is_rolled_back() -> Result<()> {
    let mut c = Case::house()?;
    c.ir["syntax"]["alternatives"][3]["aliases"] = json!([{"text":"get"}]);
    let failed = c.run(8, 1024)?;
    assert_eq!(failed["passed"], false);
    assert!(failed["blocked"].is_string());
    assert!(
        failed["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s != "get window")
    );
    assert!(failed["verdict"]["met_at"]["inside"].is_null());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn nested_pickup_and_home_unload_preserve_the_milestone() -> Result<()> {
    let mut c = Case::new(
        "zork1",
        "cretin",
        "West of House",
        &[("leaflet", "leaflet"), ("small mailbox", "mailbox")],
    )?;
    c.domain["trips"]["work"]["finish"] = json!(false);
    c.oracle["milestones"] = json!([{"id":"done","reach":"in=leaflet:cretin"}]);
    c.oracle["win"] = json!("here=leaflet");
    let result = c.run(3, 4)?;
    assert_eq!(result["passed"], true, "{result}");
    assert_eq!(result["verdict"]["met_at"]["done"], 2);
    assert_eq!(result["inputs"][2], "drop leaflet");
    assert_eq!(result["executed"], 4);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn repeat_requires_verified_progress_and_honors_depth() -> Result<()> {
    let mut c = Case::new("counter", "Clock", "Clock", &[])?;
    c.oracle["milestones"] = json!([{"id":"done","reach":"global:3=3"}]);
    c.oracle["win"] = json!("global:3=3");
    c.domain["methods"]["done"] = json!({"mode":"repeat","binding":[8,[]],"advance":3});
    let result = c.run(3, 3)?;
    assert_eq!(result["passed"], true, "{result}");
    assert_eq!(result["executed"], 3);
    let blocked = c.run(2, 3)?;
    assert_eq!(blocked["passed"], false);
    assert_eq!(blocked["inputs"].as_array().unwrap().len(), 2);
    c.domain["methods"]["done"]["advance"] = json!(1);
    let stalled = c.run(3, 3)?;
    assert_eq!(stalled["passed"], false);
    assert_eq!(stalled["inputs"], json!([]));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn clock_modes_and_light_transitions_are_observable() -> Result<()> {
    let mut c = Case::house()?;
    c.oracle["milestones"] = json!([
        {"id":"observe","reach":"turns>=1"},
        {"id":"advance","reach":"turns>=2","after":[{"earlier":"observe"}]},
        {"id":"inside","reach":"room=Kitchen","after":["advance"]},
        {"id":"lit","reach":"set=brass lantern,19","after":["inside"]},
        {"id":"done","reach":{"all":["in=brass lantern:cretin","clear=brass lantern,19"]},
         "rising":true,"after":[{"earlier":"lit"}]}
    ]);
    c.oracle["win"] = json!("clear=brass lantern,19");
    c.domain["light"] = json!({"lamp":"brass lantern","alternative":"torch"});
    c.domain["trips"] =
        json!({"work":{"goals":["observe","advance","inside","lit","done"],"finish":true}});
    c.domain["methods"] = json!({
        "observe":{"mode":"drift"},"advance":{"mode":"wait","needs":["observe"]},
        "inside":{"needs":["advance","set=kitchen window,11"],"at":"Kitchen"},
        "set=kitchen window,11":{"at":"Behind House","needs":["advance"]},
        "in=brass lantern:cretin":{"needs":["inside"]},
        "lit":{"needs":["in=brass lantern:cretin"]},
        "done":{"needs":["lit"],"binding":[7,["brass lantern"]]}
    });
    let result = c.run(10, 1024)?;
    assert_eq!(result["passed"], true, "{result}");
    let met = &result["verdict"]["met_at"];
    assert_eq!(met["observe"], 1);
    assert_eq!(met["advance"], 2);
    assert_eq!(met["lit"], 9);
    assert_eq!(met["done"], 10);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn concurrent_orders_join_and_select_from_the_live_global() -> Result<()> {
    let mut c = Case::new("counter", "Clock", "Clock", &[])?;
    c.oracle["milestones"] = json!([{"id":"done","reach":"global:3=3","after":["one"]},{"id":"one","reach":"global:3=1"}]);
    c.oracle["win"] = json!("global:3=3");
    c.domain["trips"]["work"]["concurrent"] = json!(true);
    c.domain["methods"] = json!({
        "one":{"binding":[8,[]]},
        "two":{"reach":"global:3=2","needs":["one"],"intent":"wait"},
        "done":{"needs":["two"],"match_global":[3,["invalid","invalid","wait"]]}
    });
    let result = c.run(3, 3)?;
    assert_eq!(result["passed"], true, "{result}");
    assert_eq!(result["verdict"]["met_at"]["one"], 1);
    c.domain["methods"]["one"]["needs"] = json!(["two"]);
    let cycle = c.run(3, 3)?;
    assert!(cycle["blocked"].as_str().unwrap().contains("cyclic"));
    assert_eq!(cycle["executed"], 0);
    c.domain["methods"]["two"]["intent"] = json!("wait. wait");
    assert!(c.run(3, 3).is_err());
    Ok(())
}

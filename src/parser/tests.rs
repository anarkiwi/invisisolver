use super::*;

fn fixture() -> Result<(Vec<u8>, Value)> {
    let story = fs::read("target/zork1.z3")?;
    let game = Game::new(&story)?;
    let ir = json!({
        "schema":[1,4],"version":3,"story":{"sha256":game.program.story().sha256()},
        "dispatch":{"perform":22830,"candidates":[{"routine":22830,"action":[102],"direct":[88],"indirect":[158],"actor":[146],
            "stages":[{"pc":22938,"sources":[]},{"pc":22957,"sources":[{"phase":"actor"}]}]}]},
        "routines":[{"id":22830,"entry":22845}],
        "dictionary":[
            {"text":"box","data":[128,1,0]},
            {"text":"mailbo","data":[128,1,0]},
            {"text":"leafle","data":[128,1,0]},
            {"text":"north","data":[19,31,0]},
            {"text":"n","data":[19,31,0]},
            {"text":"invalid","data":[0]}
        ],
        "syntax":{"alternatives":[
            {"arity":1,"slots":[{}],"aliases":[{"text":"get"},{"text":"take"}]},
            {"arity":1,"slots":[{}],"aliases":[{"text":"open"}]},
            {"arity":2,"slots":[{},{"preposition":248,"aliases":[{"text":"from"}]}],"aliases":[{"text":"get"}]}
        ]}
    });
    Ok((story, ir))
}

fn input(report: &Value, action: u16, direct: u16, indirect: u16) -> Option<&str> {
    rows(&report["bindings"]).iter().find(|hit| {
        let b = &hit["binding"];
        b["action"] == action && b["direct"] == direct && b["indirect"] == indirect
    })?["input"]
        .as_str()
}

#[test]
#[ignore = "requires fixtures"]
fn command_search_isolated_at_the_prompt() -> Result<()> {
    let (story, ir) = fixture()?;
    let game = Game::new(&story)?;
    let options = Options::parse(&[])?;
    let closed = enumerate(&game, &ir, &options)?;
    assert_eq!(input(&closed, 140, 31, 0), Some("n"));
    assert_eq!(input(&closed, 46, 230, 0), Some("open box"));
    assert_eq!(input(&closed, 96, 76, 0), None);
    assert!(
        !rows(&closed["bindings"])
            .iter()
            .any(|v| v["binding"]["direct"] == 194)
    );
    assert_eq!(closed["phases"][1]["outcomes"]["intercepted"], 2);
    assert_eq!(closed["pair_phrases"], 2);
    let prefix = vec!["open mailbox".into()];
    let open = enumerate(
        &game,
        &ir,
        &Options {
            prefix: prefix.clone(),
            ..options
        },
    )?;
    assert_eq!(input(&open, 96, 76, 230), Some("get leafle from box"));
    assert_eq!(open["pair_phrases"], 3);
    assert!(
        rows(&open["bindings"])
            .iter()
            .all(|v| v["binding"]["actor"] == 44)
    );
    let mut vm = Vm::new(&game, 1);
    crate::begin(
        &mut vm,
        &[prefix[0].clone(), input(&open, 96, 76, 230).unwrap().into()],
    )?;
    assert_eq!(crate::objects::parent(vm.memory(), 76), 44);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn compare_pair_modes_and_thread_counts() -> Result<()> {
    let (story, ir) = fixture()?;
    let game = Game::new(&story)?;
    let sweep = |pairs, threads| -> Result<Value> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()?;
        pool.install(|| {
            enumerate(
                &game,
                &ir,
                &Options {
                    seed: 1,
                    pairs,
                    ..Options::default()
                },
            )
        })
    };
    let all = sweep(Pairs::All, 1)?;
    assert_eq!(all, sweep(Pairs::All, 2)?);
    assert_eq!(all["phases"][2]["probes"], 9);
    let compressed = sweep(Pairs::Profiles, 2)?;
    assert_eq!(compressed["phases"][2]["probes"], 1);
    let keys = |r: &Value| {
        rows(&r["bindings"])
            .iter()
            .map(|h| h["binding"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&all), keys(&compressed));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn checks_ir_and_uses_prefix_file() -> Result<()> {
    let (story, mut ir) = fixture()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ir.json");
    let commands = dir.path().join("prefix");
    fs::write(&commands, "open mailbox\n")?;
    fs::write(&path, ir.to_string())?;
    let args = [
        format!("--ir={}", path.display()),
        format!("--from={}", commands.display()),
        "--pairs=none".into(),
        "--aliases".into(),
        "--seed=7".into(),
    ];
    let report = run(&story, &args)?;
    assert_eq!(report["seed"], 7);
    assert_eq!(report["unary_templates"], 3);
    assert_eq!(report["phases"][2]["probes"], 0);
    assert_eq!(input(&report, 96, 76, 0), Some("get"));
    for (field, bad) in [
        ("/dispatch/perform", json!(1)),
        ("/schema", json!([1, 3])),
        ("/story/sha256", json!("other")),
    ] {
        let old = ir.pointer(field).unwrap().clone();
        *ir.pointer_mut(field).unwrap() = bad;
        fs::write(&path, ir.to_string())?;
        assert!(run(&story, &args).is_err());
        *ir.pointer_mut(field).unwrap() = old;
    }
    Ok(())
}

#[test]
fn slots_require_an_actual_preposition_alias() {
    let ir = json!({"syntax":{"alternatives":[
        {"arity":1,"slots":[{"preposition":1}],"aliases":[{"text":"look"}]},
        {"arity":1,"slots":[{"preposition":1,"aliases":[{"text":"under"},{"text":"at"}]}],"aliases":[{"text":"look"}]},
        {"arity":2,"slots":[{},{}],"aliases":[{"text":"give"}]},
        {"arity":2,"slots":[{}],"aliases":[{"text":"bad"}]}
    ]}});
    let forms = Forms::new(&ir, false);
    assert_eq!(forms.unary, BTreeSet::from(["look at ".into()]));
    assert_eq!(forms.binary, BTreeSet::from([("give ".into(), " ".into())]));
    assert_eq!(Forms::new(&ir, true).unary.len(), 2);
    assert!(Options::parse(&["--pairs=bad".into()]).is_err());
    assert!(Options::parse(&["bad".into()]).is_err());
}

#[test]
fn noun_and_adjective_roles_split_equal_unary_profiles() {
    let ir = json!({"dictionary":[
        {"text":"orange","data":[160]}, {"text":"fruit","data":[128]},
        {"text":"tangerine","data":[128]}
    ]});
    let nouns = lexicon::phrases(&ir);
    let binding = Binding {
        intent: Intent {
            actor: None,
            action: 1,
            direct: 2,
            indirect: 0,
        },
        stage: 3,
    };
    let profiles = vec![vec![(0, binding)]; nouns.len()];
    assert_eq!(
        pair_phrases(Pairs::Profiles, &ir, &nouns, profiles),
        ["fruit", "orange"]
    );
}

#[test]
#[ignore = "requires fixtures"]
fn prefix_can_respond_to_a_key_prompt() -> Result<()> {
    let game = Game::new(&fs::read("target/windows.z5")?)?;
    let mut vm = Vm::new(&game, 1);
    let (_, enters) = prompt(&mut vm, &["key".into(), "f1".into()])?;
    assert_eq!(enters, 0);
    assert!(!vm.asks_key());
    vm.line("second")?;
    assert!(vm.run(&BTreeSet::new())?.text.contains("second"));
    assert!(prompt(&mut Vm::new(&game, 1), &["key".into()]).is_err());
    Ok(())
}

#[test]
fn inverse_options_require_one_fixed_binding() {
    for args in [
        vec!["--bind=1:2:3"],
        vec!["--bind=1:2:3:x"],
        vec!["--bind=1:2:3:4", "--pairs=all"],
        vec!["--bind=0:1:2:0", "--aliases"],
        vec!["--bind=1:2:3:0", "--bind=2:1:4:0"],
    ] {
        assert!(Options::parse(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
    }
}

#[test]
#[ignore = "requires fixtures"]
fn inverse_replays_each_alias_and_observes_a_transfer() -> Result<()> {
    let (story, mut ir) = fixture()?;
    ir["dictionary"][0]["address"] = json!(257);
    ir["dictionary"][1]["address"] = json!(258);
    ir["dictionary"][2]["address"] = json!(259);
    ir["objects"] = json!([
        {"id":230,"properties":[{"id":18,"data":[1,1,1,2]}]},
        {"id":76,"properties":[{"id":18,"data":[1,3]}]}
    ]);
    ir["syntax"]["alternatives"][2]["action"] = json!(96);
    let game = Game::new(&story)?;
    let mut options = Options::parse(&["--bind=44:96:76:230".into()])?;
    let closed = enumerate(&game, &ir, &options)?;
    assert_eq!(closed["candidates"], 2);
    assert_eq!(closed["matched"], 0);
    options.prefix.push("open mailbox".into());
    let open = enumerate(&game, &ir, &options)?;
    assert_eq!(open["matched"], 2);
    assert_eq!(open["attempts"][0]["input"], "get leafle from box");
    for attempt in rows(&open["attempts"]) {
        assert_eq!(attempt["changes"]["moves"]["76"], 44);
        assert_eq!(attempt["dispatches"][0]["stage"], 22957);
        assert_eq!(attempt["outcome"], "line");
    }
    ir["dispatch"]["candidates"][0]["actor"] = json!([146, 147]);
    assert!(enumerate(&game, &ir, &options).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn addressed_dispatches_keep_selection_and_movement_separate() -> Result<()> {
    let game = Game::new(&fs::read("target/suspended.z3")?)?;
    let ir = json!({
        "schema":[1,4],"version":3,"story":{"sha256":game.program.story().sha256()},
        "dispatch":{"perform":25954,"candidates":[{"routine":25954,"action":[145],"direct":[143],"indirect":[144],"actor":[130],
        "stages":[{"pc":26076,"sources":[{"phase":"actor"}]}]}]},
        "routines":[{"id":25954,"entry":25969}],
        "dictionary":[{"address":257,"text":"waldo","data":[128]}],
        "objects":[{"id":155,"properties":[{"id":18,"data":[1,1]}]},{"id":156,"properties":[{"id":18,"data":[1,1]}]}],
        "syntax":{"alternatives":[{"action":106,"arity":1,"slots":[{}],"aliases":[{"text":"go"}],"handler":{"address":100}}]},
        "exits":{"readers":[{"routine":100}],"directions":[{"number":28,"words":["n"]}]}
    });
    let options = Options::parse(&["--bind=155:106:28:0".into()])?;
    let report = enumerate(&game, &ir, &options)?;
    let attempt = rows(&report["attempts"])
        .iter()
        .find(|a| a["input"] == "waldo, n")
        .unwrap();
    assert_eq!(attempt["matched"], true);
    assert_eq!(attempt["dispatches"][0]["action"], 98);
    assert_eq!(attempt["dispatches"][1]["actor"], 155);
    assert_eq!(attempt["changes"]["moves"]["155"], 113);
    let mut vm = Vm::new(&game, 1);
    let (start, _) = prompt(&mut vm, &[])?;
    let mut observer = Grounding::new(&ir, &game)?;
    let watch = BTreeSet::new();
    let line = "waldo, n";
    for actor in [155, 156] {
        vm.restore(&start);
        observer.execute(&mut vm, &watch, (), (0, line), Some(actor), false)?;
        assert_eq!(crate::objects::parent(vm.memory(), 155), 113);
    }
    let stats = observer.report();
    assert_eq!(stats["matched"], 1);
    assert_eq!(stats["ambiguous"], 2);
    assert_eq!(stats["multiple"], 2);
    assert_eq!(stats["unresolved"][line]["mismatched"], 1);
    assert_eq!(stats["observed_actions"], 1);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn destination_counts_the_attempt_once_and_replays_it() -> Result<()> {
    use crate::oracle::scaffold::{Mode, solve};
    let (story, mut ir) = fixture()?;
    let mut vm = crate::goal::boot(&story, 1)?;
    crate::begin(&mut vm, &[])?;
    let start = crate::goal::global(vm.memory(), 0);
    vm.line("north")?;
    vm.run(&BTreeSet::new())?;
    let end = crate::goal::global(vm.memory(), 0);
    let atom = format!("global:0={end}");
    let spec = json!({"version":2,"story_sha256":ir["story"]["sha256"],
        "milestones":[{"id":"visit","reach":atom}],"require":"visit","win":atom});
    ir["objects"] = json!([{"id":start},{"id":end}]);
    ir["syntax"]["alternatives"] = json!([{"action":140,"arity":1,"slots":[{}],"aliases":[{"text":"go"}],"handler":{"address":100}}]);
    ir["exits"] = json!({"readers":[{"routine":100}],"directions":[{"number":31,"words":["north"]}],
         "exits":[{"object":start,"to":end,"direction":31,"kind":"to"}]});
    let probe = |model: &Value| {
        solve(
            &story,
            &model.to_string(),
            &spec.to_string(),
            1,
            1,
            1,
            Mode::Destination,
        )
    };
    let run = probe(&ir)?;
    assert_eq!(run["passed"], true);
    assert_eq!(run["inputs"], json!(["north"]));
    assert_eq!(run["executed"], 1);
    assert_eq!(run["search"]["parser"]["matched"], 1);
    assert_eq!(run["search"]["parser"]["turns"], 1);
    ir["dispatch"]["candidates"][0]["stages"] = json!([]);
    let fallback = probe(&ir)?;
    assert_eq!(fallback["inputs"], run["inputs"]);
    assert!(fallback["search"].get("parser").is_none());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn interaction_reaches_a_writer_through_a_helper_and_checks_actual_dispatch() -> Result<()> {
    use crate::oracle::scaffold::{Mode, solve};
    let (story, mut ir) = fixture()?;
    assert!(crate::plan::interactions(&story, &ir, None).is_err());
    ir["schema"] = json!([1, 5]);
    ir["dictionary"][0]["address"] = json!(257);
    ir["objects"] = json!([{"id":230,"properties":[{"id":18,"data":[1,1]}]}]);
    ir["syntax"]["alternatives"] =
        json!([{"action":46,"arity":1,"slots":[{"find":22}],"aliases":[{"text":"open"}]}]);
    ir["dependencies"] = json!({
        "bindings":{"88":["direct"],"102":["action"]},
        "regions":[{"kind":"attribute","object":null,"bit":11,"writers":[{"routine":34888,"pc":34919,"literal":1}]}],
        "contexts":[0,0],"summaries":[{"may_write":[0],"unknown":true}]
    });
    ir["outcomes"] = json!({"alternatives":[{"syntax":0,"action":46,"roots":[0]}]});
    ir["effect_paths"] = json!({"roots":[{"context":0}],"contexts":[
        {"routine":10,"sites":[{"pc":12,"callees":[0,1]}]},
        {"routine":34888,"arguments":[null],"sites":[{"pc":34919,"guards":[{"pc":34893,"when":true},{"pc":34906,"when":false}]}]}
    ]});
    let routines = ir["routines"].as_array_mut().unwrap();
    routines.push(json!({"id":10,"instructions":[{"pc":12,"op":"call","operands":[{"large":17444},{"variable":88}]}]}));
    routines.push(json!({"id":34888,"instructions":[
        {"pc":34893,"op":"test_attr","operands":[{"variable":88},{"small":18}]},
        {"pc":34906,"op":"test_attr","operands":[{"variable":88},{"small":11}]},
        {"pc":34919,"op":"set_attr","operands":[{"variable":1},{"small":11}],"origins":[[{"variable":1}],[{"constant":11}]]}
    ]}));
    let catalog = crate::plan::interactions(&story, &ir, Some("small mailbox"))?;
    assert_eq!(catalog["target"], 230);
    assert_eq!(catalog["writers"]["0"]["writers"][0]["pc"], 34919);
    assert_eq!(catalog["forms"]["0"]["verbs"], json!(["open"]));
    assert_eq!(catalog["patterns"][0]["pc"], 34919);
    let spec = json!({"version":2,"story_sha256":ir["story"]["sha256"],
        "milestones":[{"id":"boot","reach":{"not":"death"}}],"require":"boot","win":format!("pc={:x}",34919)});
    let run = |ir: &Value, mode| solve(&story, &ir.to_string(), &spec.to_string(), 1, 1, 3, mode);
    assert_eq!(run(&ir, Mode::ExploreOnce)?["executed"], 0);
    let result = run(&ir, Mode::Interact)?;
    assert_eq!(result["inputs"], json!(["open box"]));
    let report = &result["search"]["interactions"];
    assert_eq!(report["predictions"]["verified_writers"], json!([34919]));
    assert_eq!(report["observed"]["attributes"]["dynamic"], 1);
    assert_eq!(result["verdict"]["win"], true);
    ir["syntax"]["alternatives"][0]["aliases"][0]["text"] = json!("close");
    let missed = run(&ir, Mode::Interact)?;
    assert_eq!(
        missed["search"]["interactions"]["predictions"]["verified"],
        0
    );
    assert_eq!(missed["passed"], false);
    ir["outcomes"]["alternatives"][0]["roots"] = json!([8]);
    assert!(crate::plan::interactions(&story, &ir, None).is_err());
    Ok(())
}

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
        actor: None,
        action: 1,
        direct: 2,
        indirect: 0,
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

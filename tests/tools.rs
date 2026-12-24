use anyhow::{Result, ensure};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{fs, process::Command};

fn cli(story: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
        .env("RAYON_NUM_THREADS", "2")
        .arg(format!("target/{story}.z3"))
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}

fn timed(args: &[&str]) -> Result<Value> {
    Ok(serde_json::from_str(&cli("timed", args)?)?)
}

#[test]
#[ignore = "requires fixtures"]
fn find_and_debug_switch() -> Result<()> {
    let hits = timed(&["--probe", "--change=global:3", "red", "blue"])?;
    assert_eq!(hits["turns"], 2);
    assert_eq!(hits["results"].as_array().unwrap().len(), 1);
    assert_eq!(hits["results"][0]["commands"], json!(["red"]));
    let dir = tempfile::tempdir()?;
    let witness = dir.path().join("report");
    fs::write(&witness, hits.to_string())?;
    let flag = format!("--witness={}", witness.display());
    let view = cli("timed", &["--debug", &flag, "--result=0"])?;
    assert!(view.contains("sread"));
    assert!(cli("timed", &["--debug", &flag, "--result=1"]).is_err());
    assert!(cli("counter", &["--debug", &flag]).is_err());
    let red = dir.path().join("red");
    let blue = dir.path().join("blue");
    fs::write(&red, "red\n")?;
    fs::write(&blue, "blue\n")?;
    let red = red.to_str().unwrap();
    let blue = blue.to_str().unwrap();
    let slice = timed(&["--slice", red, "global:3"])?;
    let events = slice["slice"].as_array().unwrap();
    assert!(events.iter().any(|e| e["input"] == true));
    let store = events.last().unwrap();
    assert_eq!(store["writes"][1][1], 1);
    let pc = format!("{:x}", store["pc"].as_u64().unwrap());
    let cmp = timed(&["--compare", red, blue, "--frotz", "--seed=7"])?;
    assert_eq!(cmp["left"]["next_pc"], store["pc"]);
    assert_ne!(cmp["left"]["next_pc"], cmp["right"]["next_pc"]);
    assert_eq!(timed(&["--compare", red, red])?["control_diverged"], false);
    assert_eq!(timed(&["--slice", red, &format!("pc:{pc}")])?, slice);
    let debug = cli(
        "timed",
        &[
            "--probe",
            &format!("--pc={pc}"),
            "--debug-hit",
            "blue",
            "red",
        ],
    )?;
    assert!(debug.contains(&format!("Ready 0x{pc}")));
    let report = timed(&[
        "--probe",
        &format!("--from={red}"),
        &format!("--from={blue}"),
        "--all",
        "--depth=2",
        "--change=global:5",
        "red",
        "blue",
        "wait",
    ])?;
    assert_eq!(
        report["results"][0]["commands"],
        json!(["red", "blue", "wait"])
    );
    assert!(cli("timed", &["--probe", "--change=global:240", "wait"]).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn coverage_and_index() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let probe = dir.path().join("coverage.json");
    let db = dir.path().join("story.sqlite");
    let report = cli(
        "suspended",
        &["--probe", "--depth=2", "poet,w", "poet,west"],
    )?;
    fs::write(&probe, &report)?;
    let data: Value = serde_json::from_str(&report)?;
    assert!(!data["calls"].as_array().unwrap().is_empty());
    let cov = format!("--coverage={}", probe.display());
    let path = db.to_str().unwrap();
    cli("suspended", &["--index", path, &cov])?;
    cli("suspended", &["--index", path, &cov])?;
    assert!(cli("timed", &["--index", path]).is_err());
    assert!(cli("timed", &["--disasm", &cov]).is_err());
    let conn = Connection::open(&db)?;
    let count = |sql| conn.query_row::<i64, _, _>(sql, [], |r| r.get(0));
    assert_eq!(count("SELECT count(*) FROM probes")?, 1);
    assert_eq!(
        count("SELECT count(*) FROM witnesses")?,
        data["results"].as_array().unwrap().len() as i64
    );
    assert_eq!(
        count("SELECT count(*) FROM coverage WHERE pc NOT IN (SELECT pc FROM instructions)")?,
        0
    );
    assert!(count("SELECT count(*) FROM objects WHERE lower(name)='poet'")? > 0);
    assert!(count("SELECT count(*) FROM xrefs WHERE symbol LIKE 'routine:%'")? > 0);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn trace_cost_preserves_instruction_count() -> Result<()> {
    let out = cli("timed", &["--bench", "5", "red", "blue"])?;
    let rows = out
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["turns"], 10);
    assert_eq!(rows[0]["instructions"], rows[1]["instructions"]);
    assert!(rows[0]["instructions"].as_u64().unwrap() > 10);
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn single_policy_evaluation() -> Result<()> {
    let evaluate = |threads: &str, suite: &str, policy: &str| -> Result<Value> {
        let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
            .env("RAYON_NUM_THREADS", threads)
            .args(["--evaluate", suite, policy])
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    let suite = "tests/study.json";
    let report = evaluate("1", suite, "globals")?;
    assert_eq!(report, evaluate("3", suite, "globals")?);
    let projected = evaluate("1", suite, "world-globals")?;
    assert_eq!(projected, evaluate("3", suite, "world-globals")?);
    for (i, story) in ["timed", "counter", "puzzle"].iter().enumerate() {
        let row = &projected["cases"][i];
        let mut args = vec![
            row["case"]["goal"].as_str().unwrap().to_owned(),
            row["case"]["depth"].to_string(),
            row["case"]["seed"].to_string(),
            "--world-globals".to_owned(),
        ];
        args.extend(serde_json::from_value::<Vec<String>>(
            row["case"]["commands"].clone(),
        )?);
        let actual = cli(story, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
        let route: Vec<String> =
            serde_json::from_value(row["result"]["results"][0]["commands"].clone())?;
        assert!(actual.ends_with(&format!("goal reached: {}\n", route.join(" / "))));
    }
    let rows = &report["cases"];
    for (i, length) in [6, 8, 2].into_iter().enumerate() {
        assert_eq!(rows[i]["result"]["verified_length"], length);
    }
    let edges = evaluate("2", suite, "edges")?;
    assert_eq!(edges["cases"][0]["result"]["stop"], "frontier");
    assert_eq!(edges["cases"][1]["result"]["results"], json!([]));
    assert_eq!(edges["cases"][2]["result"]["verified_length"], 2);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bounded.json");
    let mut case = rows[0]["case"].clone();
    case["budget"] = json!(4);
    fs::write(&path, json!([case]).to_string())?;
    let path = path.to_str().unwrap();
    for policy in ["all", "globals", "exact", "world", "world-globals"] {
        let bounded = evaluate("2", path, policy)?;
        let result = &bounded["cases"][0]["result"];
        assert_eq!(result["turns"], 4);
        assert_eq!(result["stop"], "budget");
        assert!(result["verified_length"].is_null());
    }
    let stories = evaluate("2", "tests/study-stories.json", "globals")?;
    for (i, length) in [2, 4].into_iter().enumerate() {
        assert_eq!(stories["cases"][i]["result"]["verified_length"], length);
    }
    assert!(evaluate("1", path, "invalid").is_err());
    fs::write(path, json!([case, case]).to_string())?;
    assert!(evaluate("1", path, "edges").is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn human_goal_oracles() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = |name: &str| dir.path().join(name).display().to_string();
    let fixture = path("goals");
    let candidate = path("commands");
    let source = path("source");
    let compile = |input: &str| cli("zork1", &["--goal-oracles", input, "1", &candidate]);
    let check = || cli("zork1", &["--check-goals", &fixture, &candidate]);
    let data = compile("tests/oracles/mailbox.solution")?;
    assert_eq!(data, fs::read_to_string("tests/oracles/mailbox.json")?);
    fs::write(&fixture, data)?;
    check()?;
    fs::write(&candidate, "open mailbox\nget leaflet\n")?;
    assert!(check().is_err());
    fs::write(
        &candidate,
        "north\nwest\nopen mailbox\ntake leaflet\nclose mailbox\n",
    )?;
    let report: Value = serde_json::from_str(&check()?)?;
    assert_eq!(
        report["hits"].as_array().unwrap().last().unwrap()["turn"],
        5
    );
    assert!(cli("planetfall", &["--check-goals", &fixture, &candidate]).is_err());
    fs::write(&source, "# route\nnorth\n")?;
    fs::write(&fixture, compile(&source)?)?;
    assert!(check().is_err());
    fs::write(
        &source,
        "@capture noun 7 small {}\nopen ${noun}\n@goal state=open(small mailbox)\n",
    )?;
    fs::write(&fixture, compile(&source)?)?;
    assert_eq!(fs::read_to_string(&candidate)?, "open mailbox\n");
    check()?;
    for bad in [
        "north\n@goal room=West of House",
        "@capture x 3 missing {}",
        "open ${unknown}",
        "@typo",
    ] {
        fs::write(&source, bad)?;
        assert!(compile(&source).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn planning_fixtures() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source");
    let path = source.to_str().unwrap();
    for (story, name) in [
        ("zork1", "mail"),
        ("zork1", "garlic"),
        ("planetfall", "deck"),
        ("suspended", "robots"),
    ] {
        let base = format!("tests/oracles/planning/{name}");
        let actual = cli(story, &["--goal-oracles", &format!("{base}.solution")])?;
        assert_eq!(actual, fs::read_to_string(format!("{base}.json"))?);
    }
    for bad in [
        "north\n@milestone x all=x room=North of House",
        "north\n@milestone x room=North of House\n@milestone x room=North of House",
        "north\n@actors",
    ] {
        fs::write(path, bad)?;
        assert!(cli("zork1", &["--goal-oracles", path]).is_err());
    }
    fs::write(
        path,
        "open mailbox\n@milestone access state=open(small mailbox)\nget leaflet\n@terminal done any=access state=carry(leaflet)",
    )?;
    let data = cli("zork1", &["--goal-oracles", path])?;
    let fixture = dir.path().join("fixture");
    fs::write(&fixture, &data)?;
    let value: Value = serde_json::from_str(&data)?;
    let last = value["goals"].as_array().unwrap().last().unwrap();
    assert_eq!(last["deletion_losses"], json!(["access"]));
    assert_eq!(last["swap_losses"], json!(["access"]));
    assert_eq!(last["wait_losses"], json!(["access"]));
    assert_eq!(last["requires"]["any"], json!(["access"]));
    fs::write(path, "open mailbox\nget leaflet")?;
    cli("zork1", &["--check-goals", fixture.to_str().unwrap(), path])?;
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn bounded_planner() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let suite = dir.path().join("suite");
    let evaluate = |cases: Value| -> Result<Value> {
        fs::write(&suite, cases.to_string())?;
        let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
            .env("RAYON_NUM_THREADS", "2")
            .arg("--evaluate-planner")
            .arg(&suite)
            .arg("subgoals")
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    let cases: Vec<Value> = serde_json::from_slice(&fs::read("tests/study-planning.json")?)?;
    let get = |name: &str| cases.iter().find(|c| c["name"] == name).unwrap().clone();
    let mut short = get("leaflet");
    short["depth"] = json!(1);
    let mut bounded = get("completion");
    bounded["budget"] = json!(1);
    let mut restored = get("restored");
    restored["generator"] = json!("zil");
    let result = evaluate(json!([short, bounded, get("leaflet-local"), restored]))?;
    let rows = &result["cases"];
    assert_eq!(rows[0]["result"]["stop"], "depth");
    assert_eq!(rows[1]["result"]["stop"], "budget");
    assert_eq!(rows[1]["result"]["states"], 1);
    assert_eq!(rows[2]["result"]["verified_length"], 1);
    assert_eq!(rows[3]["result"]["verified_length"], 3);
    for (key, value) in [
        ("seed", json!(2)),
        ("setup", json!(["look"])),
        ("setup", json!(["open mailbox", "take leaflet"])),
        ("goal", json!("room=Kitchen")),
        ("kind", json!("joint")),
        ("target", json!("unknown")),
    ] {
        let mut bad = get("leaflet-local");
        bad[key] = value;
        assert!(evaluate(json!([bad])).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn assistance_uses_live_prompts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("suite");
    let evaluate = |case: &Value, policy: &str| -> Result<Value> {
        fs::write(&path, json!([case]).to_string())?;
        let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
            .env("RAYON_NUM_THREADS", "2")
            .arg("--evaluate-planner")
            .arg(&path)
            .arg(policy)
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice::<Value>(&out.stdout)?["cases"][0]["result"].take())
    };
    let cases: Vec<Value> = serde_json::from_slice(&fs::read("tests/study-assistance.json")?)?;
    let mut case = cases.into_iter().find(|c| c["name"] == "restored").unwrap();
    case["generator"] = json!("zil");
    let direct = evaluate(&case, "autonomous")?;
    let unordered = evaluate(&case, "milestones")?;
    let ordered = evaluate(&case, "dependencies")?;
    assert_eq!(direct["attempts"][0]["goal"], case["goal"]);
    assert_eq!(unordered["attempts"][0]["goal"], "state=carry(leaflet)");
    assert_eq!(ordered["attempts"][0]["goal"], "state=open(small mailbox)");
    for result in [&direct, &unordered, &ordered] {
        assert_eq!(result["verified_length"], 3);
        assert_eq!(result["progress"].as_array().unwrap().len(), 2);
        assert_eq!(result["prefix"], json!([]));
        assert_eq!(result["commands"], direct["commands"]);
    }
    let fixture = dir.path().join("fixture");
    let mut data: Value = serde_json::from_slice(&fs::read(case["fixture"].as_str().unwrap())?)?;
    let goals = data["goals"].as_array_mut().unwrap();
    for g in &mut *goals {
        g.as_object_mut().unwrap().remove("requires");
    }
    goals.reverse();
    fs::write(&fixture, data.to_string())?;
    let mut shuffled = case.clone();
    shuffled["fixture"] = json!(fixture);
    assert_eq!(evaluate(&shuffled, "milestones")?, unordered);
    assert_eq!(evaluate(&shuffled, "autonomous")?, direct);
    data["goals"].as_array_mut().unwrap().extend([
        json!({"id":"initial","goal":"room=West of House","turn":1,"required":false}),
        json!({"id":"closed","goal":"state=closed(small mailbox)","turn":3,"required":false}),
    ]);
    fs::write(&fixture, data.to_string())?;
    let observed = evaluate(&shuffled, "milestones")?;
    assert_eq!(
        observed["progress"],
        json!([
            "state=carry(leaflet)",
            "state=closed(small mailbox)",
            "state=open(small mailbox)"
        ])
    );
    assert_eq!(observed["commands"], direct["commands"]);
    case["budget"] = ordered["attempts"][0]["states"].clone();
    let bounded = evaluate(&case, "dependencies")?;
    assert_eq!(bounded["stop"], "budget");
    assert_eq!(bounded["prefix"].as_array().unwrap().len(), 1);
    assert_eq!(bounded["progress"], json!(["state=open(small mailbox)"]));
    assert_eq!(bounded["commands"], json!([]));
    case["kind"] = json!("local");
    case["setup"] = json!(["open mailbox"]);
    assert!(evaluate(&case, "dependencies").is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn audit_checkpoint_transitions() -> Result<()> {
    let audit =
        |solution: &str, from: &str, to: &str, generator: &str, budget: &str| -> Result<Value> {
            Ok(serde_json::from_str(&cli(
                "zork1",
                &[
                    "--audit-transition",
                    solution,
                    from,
                    to,
                    generator,
                    "1",
                    budget,
                ],
            )?)?)
        };
    let mail = "tests/oracles/planning/mail.solution";
    let close = audit(mail, "leaflet", "restored", "zil", "1000")?;
    assert_eq!(close["planner"]["length"], 1);
    assert_eq!(close["composed_length"], 1);
    assert!(close["steps"][0]["immediate"].as_u64().unwrap() > 0);
    let garlic = "tests/oracles/planning/garlic.solution";
    let bounded = audit(garlic, "kitchen", "garlic", "explore", "1")?;
    assert_eq!(bounded["planner"]["stop"], "budget");
    assert_eq!(bounded["composed_length"], 2);
    assert_eq!(bounded["steps"][0]["immediate"], 0);
    assert!(bounded["steps"][0]["preserving"].as_u64().unwrap() > 0);
    let alt = audit(mail, "access", "leaflet", "explore", "1000")?;
    assert_eq!(alt["steps"][0]["literal"], false);
    assert_eq!(alt["composed_length"], 1);
    let missing = audit(mail, "leaflet", "restored", "explore", "1000")?;
    assert_eq!(missing["steps"][0]["immediate"], 0);
    assert_eq!(missing["planner"]["stop"], "depth");
    assert!(missing["composed_length"].is_null());
    for (before, after, gen_name) in [
        ("leaflet", "unknown", "explore"),
        ("restored", "leaflet", "explore"),
        ("leaflet", "restored", "actors"),
        ("leaflet", "restored", "invalid"),
    ] {
        assert!(audit(mail, before, after, gen_name, "1000").is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn semantic_report() -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        "wait\n".repeat(8) + "w\nget into webbing\n" + &"wait\n".repeat(12),
    )?;
    let report: Value = serde_json::from_str(&cli(
        "planetfall",
        &[
            "--ir",
            "--handlers",
            "--seed=1",
            &format!("--trace={}", file.path().display()),
        ],
    )?)?;
    let trace = format!("--trace={}", file.path().display());
    let compact: Value =
        serde_json::from_str(&cli("planetfall", &["--ir", "--trace-only", &trace])?)?;
    for field in ["trace", "story_sha256", "version"] {
        assert_eq!(compact[field], report[field]);
    }
    assert!(compact.get("functions").is_none());
    let accessed: Value = serde_json::from_str(&cli(
        "planetfall",
        &["--ir", "--trace-only", &trace, "--accesses"],
    )?)?;
    let memory = fs::read("target/planetfall.z3")?;
    let address = usize::from(u16::from_be_bytes([memory[12], memory[13]])) + 2 * 216;
    for field in ["inputs", "writes"] {
        assert!(
            accessed["trace"]["turns"][22]["accesses"][field]
                .as_array()
                .unwrap()
                .contains(&json!(address))
        );
    }
    assert!(cli("planetfall", &["--ir", "--trace-only"]).is_err());
    for other in ["--handlers", "--routine=7b24", "--stats"] {
        assert!(cli("planetfall", &["--ir", "--trace-only", &trace, other]).is_err());
    }
    assert_eq!(report["trace"]["checks"]["mismatches"], json!([]));
    assert!(
        report["trace"]["timer_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["global"] == 216
                && event["turns"].as_array().unwrap().contains(&json!(22)))
    );
    let counter = report["trace"]["turns"][22]["counters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["global"] == 216)
        .unwrap();
    assert_eq!(counter["after"], 11);
    let callback = &report["functions"][counter["callback"]["routine"].to_string()];
    let predicate = |pc: &str| &callback["defs"][callback["tests"][pc]["value"]["ref"].to_string()];
    assert_eq!(predicate("32351")["op"], "eq_any");
    assert_eq!(predicate("32351")["args"][1]["word"], 11);
    assert_eq!(predicate("32355")["op"], "inside");
    assert_eq!(
        predicate("32355")["args"],
        json!([{"word":52},{"word":230}])
    );
    for pc in [32360, 32363] {
        assert!(
            counter["subsequent_writes"]
                .as_array()
                .unwrap()
                .contains(&json!(pc))
        );
        assert!(
            callback["guards"][pc.to_string()]
                .as_array()
                .unwrap()
                .ends_with(&[json!([32351, true]), json!([32355, true])])
        );
    }
    assert_eq!(
        report["functions"]["52224"]["guards"]["52234"],
        json!([[52225, true], [52230, true]])
    );
    assert!(
        report["operators"]
            .as_object()
            .unwrap()
            .values()
            .any(|v| !v.as_array().unwrap().is_empty())
    );
    assert!(cli("planetfall", &["--ir", "--routine=0xcc00"])?.contains("52224"));
    assert!(cli("planetfall", &["--ir", "--routine=0"]).is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn semantic_views() -> Result<()> {
    let flags = ["--ir", "--routine=7b24", "--explain=0x7e68"];
    let report: Value = serde_json::from_str(&cli("planetfall", &flags)?)?;
    let row = &report["explanation"]["routines"]["31524"];
    assert_eq!(row["effects"][0]["op"], "move");
    let guard = row["guards"].as_array().unwrap().last().unwrap();
    assert_eq!(
        row["defs"][guard["value"]["ref"].to_string()]["op"],
        "inside"
    );
    let dot = cli("planetfall", &["--ir", "--routine=7b24", "--dot"])?;
    assert!(dot.contains("shape=oval") && dot.contains("0x7e68 Move") && dot.contains("nonzero"));
    let stats: Value =
        serde_json::from_str(&cli("planetfall", &["--ir", "--handlers", "--stats"])?)?;
    assert!(stats["stats"]["lifted"].as_u64().unwrap() > 0 && stats.get("functions").is_none());
    for args in [
        ["--ir", "--dot", "--handlers"],
        ["--ir", "--stats", "--dot"],
        ["--ir", "--routine=7b24", "--explain=0"],
    ] {
        assert!(cli("planetfall", &args).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn temporal_planning() -> Result<()> {
    let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
        .env("RAYON_NUM_THREADS", "2")
        .args([
            "--evaluate-planner",
            "tests/study-temporal.json",
            "temporal",
        ])
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout)?;
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for row in cases {
        let result = &row["result"];
        assert_eq!(result["stop"], "goal", "{}", row["case"]["name"]);
        assert!(
            result["verified_length"].as_u64().unwrap() <= row["case"]["depth"].as_u64().unwrap()
        );
    }
    let file = tempfile::tempdir()?;
    let facts = file.path().join("graph.jsonl");
    cli(
        "planetfall",
        &[
            "room=Courtyard",
            "31",
            "1",
            "--graph",
            "--frotz",
            "--explore",
            "--temporal",
            "--states=1000",
            &format!("--facts={}", facts.display()),
        ],
    )?;
    for seed in ["2", "3"] {
        cli(
            "planetfall",
            &[
                "room=Courtyard",
                "31",
                seed,
                "--graph",
                "--frotz",
                "--explore",
                "--temporal",
                "--states=1000",
            ],
        )?;
    }
    let rows = fs::read_to_string(facts)?;
    let forecasts = rows
        .lines()
        .filter(|line| line.contains("\"forecast\""))
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let effects = forecasts
        .iter()
        .flat_map(|v| v["forecast"].as_array().unwrap())
        .collect::<Vec<_>>();
    assert!(
        effects
            .iter()
            .any(|v| v["trigger"] == 5 && v["random"] == true && v["inside"] == false)
    );
    assert!(
        effects
            .iter()
            .any(|v| v["trigger"] == 11 && v["inside"] == true && v["moved"] == 150)
    );
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn planetfall_walkthrough() -> Result<()> {
    let guide = "target/oracle/planetfall.step1";
    let run = |story, seed| cli(story, &["--planetfall", guide, seed]);
    assert!(run("planetfall", "0").is_err());
    assert!(run("zork1", "1").is_err());
    assert!(cli("planetfall", &["--planetfall", "target/planetfall.z3"]).is_err());
    for (seed, colors) in [
        ("1", json!(["gray", "brown"])),
        ("3", json!(["brown", "blue", "red"])),
        ("41", json!(["gray", "blue"])),
    ] {
        let result: Value = serde_json::from_str(&run("planetfall", seed)?)?;
        assert_eq!(result["colors"], colors);
        assert_eq!(result["score"], 80);
        assert_eq!(result["repairs"], json!([true, true, true]));
        let text = replay_win("planetfall", seed, &result)?;
        assert!(text.contains("promotion to Lieutenant First Class."));
        assert!(text.contains("Your score would be 80 (out of 80 points)"));
    }
    Ok(())
}

fn replay_win(game: &str, seed: &str, result: &Value) -> Result<String> {
    let commands = result["commands"].as_array().unwrap();
    let mut file = tempfile::NamedTempFile::new()?;
    for cmd in commands {
        use std::io::Write;
        writeln!(file, "{}", cmd.as_str().unwrap())?;
    }
    let output = Command::new("/usr/games/dfrotz")
        .args([
            "-m",
            "-p",
            "-w",
            "240",
            "-s",
            seed,
            &format!("target/{game}.z3"),
        ])
        .stdin(file.reopen()?)
        .output()?;
    let text = String::from_utf8(output.stdout)?;

    ensure!(output.status.success(), "dfrotz replay failed");
    Ok(text)
}

#[test]
#[ignore = "requires fixtures"]
fn guided_wins() -> Result<()> {
    let jericho = "target/ablation/zork1.jericho";
    let robots = "target/oracle/suspended.txt";
    assert!(cli("zork1", &["--zork2", jericho]).is_err());
    assert!(cli("zork1", &["--zork1", robots]).is_err());
    assert!(cli("suspended", &["--suspended", robots, "0"]).is_err());
    for (game, ending, score, points) in [
        (
            "zork1",
            "Inside the Barrow",
            "Your score is 350 (total of 350 points)",
            json!(350),
        ),
        (
            "zork2",
            "conquered the Wizard of Frobozz",
            "Your score would be 400 (total of 400 points)",
            json!(400),
        ),
        (
            "zork3",
            "completed your quest in ZORK.",
            "Your potential is 7 of a possible 7",
            json!(7),
        ),
        (
            "suspended",
            "You successfully completed your task",
            "your ranking was 1.",
            Value::Null,
        ),
    ] {
        let guide = if game == "suspended" { robots } else { jericho };
        let mut paths = std::collections::HashSet::new();
        for seed in ["1", "2", "3", "13", "42"] {
            let result: Value =
                serde_json::from_str(&cli(game, &[&format!("--{game}"), guide, seed])?)?;
            assert_eq!(result["score"], points);
            assert_eq!(result["solved"], true);
            if game == "suspended" {
                assert_eq!(result["rank"], 1);
            }
            let text = replay_win(game, seed, &result)?;
            assert!(
                text.contains(ending) && text.contains(score),
                "{game} seed {seed}"
            );
            paths.insert(result["commands"].to_string());
        }
        assert!(paths.len() > 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn editable_plan() -> Result<()> {
    let guide = "target/oracle/planetfall.step1";
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("policy.json");
    let flag = format!("--plan={}", path.display());
    let solve = |plan: &Value| -> Result<Value> {
        fs::write(&path, plan.to_string())?;
        Ok(serde_json::from_str(&cli(
            "planetfall",
            &["--planetfall", guide, "3", &flag],
        )?)?)
    };
    let mut policy: Value =
        serde_json::from_str(&cli("planetfall", &["--planetfall", guide, "--show-plan"])?)?;
    let original = solve(&policy)?;
    let steps = policy["main"].as_array_mut().unwrap();
    steps.insert(0, json!({"bind":["state","room"]}));
    steps.insert(
        1,
        json!({"choose":[[
            {"route":[0,1]},
            {"mark":"discard"},
            {"bind":["state",0]},
            {"label":["COLOR",1,{"1":"discard"}]},
            {"require":["won","rollback"]}
        ],[
            {"require":[{"eq":["room",{"var":"state"}]},"binding leaked"]}
        ]]}),
    );
    let replay = solve(&policy)?;
    assert!(!original["guide_steps"].as_array().unwrap().is_empty());
    for key in [
        "commands",
        "guide_steps",
        "milestones",
        "colors",
        "score",
        "repairs",
    ] {
        assert_eq!(original[key], replay[key]);
    }
    assert_eq!(replay["plan_stats"]["rollbacks"], 1);
    assert_eq!(
        replay["probes"].as_u64().unwrap(),
        original["probes"].as_u64().unwrap() + 1
    );
    for invalid in [
        json!({"main":[{"call":"main"}]}),
        json!({"main":[{"call":"missing"}]}),
        json!({"main":[{"route":[0,9999]}]}),
        json!({"main":[{"retry":[0,[],[]]}]}),
        json!({"main":[{"choose":[]}]}),
        json!({"main":[],"unused":[]}),
    ] {
        fs::write(&path, invalid.to_string())?;
        assert!(cli("planetfall", &["--planetfall", guide, &flag, "--show-plan"]).is_err());
    }
    policy["main"][1]["choose"][0][0] = json!({"bind":["x",{"var":"missing"}]});
    assert!(
        solve(&policy)
            .unwrap_err()
            .to_string()
            .contains("unbound missing")
    );
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn reordered_excursions() -> Result<()> {
    let guide = "target/ablation/zork1.jericho";
    let mut plan: Value = serde_json::from_str(&cli("zork1", &["--zork1", guide, "--show-plan"])?)?;
    let mut steps = plan["main"]
        .as_array_mut()
        .unwrap()
        .drain(1..)
        .collect::<Vec<_>>();
    plan["main"] = json!([{"route":[0,12]},{"route":[21,24]},{"route":[12,21]}]);
    plan["main"].as_array_mut().unwrap().append(&mut steps);
    let file = tempfile::NamedTempFile::new()?;
    fs::write(file.path(), plan.to_string())?;
    let flag = format!("--plan={}", file.path().display());
    let result: Value = serde_json::from_str(&cli("zork1", &["--zork1", guide, "51", &flag])?)?;
    assert_eq!(result["score"], 350);
    assert!(replay_win("zork1", "51", &result)?.contains("Inside the Barrow"));
    let base: Value = serde_json::from_str(&cli("zork1", &["--zork1", guide, "51"])?)?;
    assert_ne!(result["commands"], base["commands"]);
    assert_eq!(
        result["commands"].as_array().unwrap().len(),
        base["commands"].as_array().unwrap().len()
    );
    assert!(
        result["probes"].as_u64().unwrap() > result["commands"].as_array().unwrap().len() as u64
    );
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn unordered_puzzles() -> Result<()> {
    let fixture = "tests/puzzles/planetfall.json";
    let solve = |file: &str| -> Result<Value> {
        Ok(serde_json::from_str(&cli(
            "planetfall",
            &["--puzzles", file, "milestones", "5000", "512", "1"],
        )?)?)
    };
    let row = solve(fixture)?;
    let goals = row["achieved"].as_array().unwrap();
    for milestone in ["pod", "webbing", "landed", "supplies", "surface"] {
        assert!(goals.contains(&json!(milestone)));
    }
    assert!(!row["terminal"].as_bool().unwrap());
    assert!(row["probes"].as_u64().unwrap() <= 5000);
    let mut task: Value = serde_json::from_str(&fs::read_to_string(fixture)?)?;
    let file = tempfile::NamedTempFile::new()?;
    let path = file.path().to_str().unwrap();
    task["goals"]["wrong"] = json!([{"parent":[0,1]}]);
    fs::write(path, task.to_string())?;
    assert!(solve(path).is_err());
    task["goals"].as_object_mut().unwrap().remove("wrong");
    task["commands"] = json!(["wait"]);
    fs::write(path, task.to_string())?;
    assert!(solve(path).is_err());
    assert!(solve("tests/puzzles/zork1.json").is_err());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn puzzle_trace_records_simultaneous_possessions() -> Result<()> {
    let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
        .env("INVISISOLVER_TRACE", "1")
        .args([
            "target/zork2.z3",
            "--puzzles",
            "tests/puzzles/zork2.json",
            "milestones",
            "500",
            "512",
            "1",
        ])
        .output()?;
    let trace = String::from_utf8(out.stderr)?;
    ensure!(out.status.success(), "{trace}");
    assert!(trace.lines().any(|line| {
        line.contains("command=\"get paper\"")
            && line.contains("gazebo[0]")
            && line.contains("gazebo[2]")
            && line.contains("partial=2")
    }));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn subset_novelty_recovers_gazebo() -> Result<()> {
    let fixture = "tests/puzzles/zork2.json";
    let mut task: Value = serde_json::from_str(&fs::read_to_string(fixture)?)?;
    let file = tempfile::NamedTempFile::new()?;
    let path = file.path().to_str().unwrap();
    let solve = |policy: &str| -> Result<Value> {
        Ok(serde_json::from_str(&cli(
            "zork2",
            &["--puzzles", path, policy, "500", "512", "1"],
        )?)?)
    };
    fs::write(path, task.to_string())?;
    let base = solve("milestones")?;
    assert!(
        !base["reached"]
            .as_array()
            .unwrap()
            .contains(&json!("gazebo"))
    );
    let candidate = solve("subsets")?;
    assert!(
        candidate["achieved"]
            .as_array()
            .unwrap()
            .contains(&json!("gazebo"))
    );
    task["goals"]["gazebo"].as_array_mut().unwrap().reverse();
    fs::write(path, task.to_string())?;
    assert_eq!(solve("subsets")?, candidate);
    Ok(())
}

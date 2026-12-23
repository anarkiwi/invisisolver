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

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
fn paired_study() -> Result<()> {
    let study = |threads: &str, suite: &str, leader: &str, candidate: &str| -> Result<Value> {
        let out = Command::new(env!("CARGO_BIN_EXE_invisisolver"))
            .env("RAYON_NUM_THREADS", threads)
            .args(["--study", suite, leader, candidate])
            .output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    let suite = "tests/study.json";
    let report = study("1", suite, "edges", "globals")?;
    assert_eq!(report, study("3", suite, "edges", "globals")?);
    assert_eq!(report["advance"], true);
    assert_eq!(report["gains"], 2);
    let rows = &report["cases"];
    assert_eq!(rows[0]["candidate"]["verified_length"], 6);
    assert_eq!(rows[1]["candidate"]["verified_length"], 8);
    assert_eq!(rows[2]["leader"]["verified_length"], 2);
    assert_eq!(rows[2]["verdict"], "equal");
    let reverse = study("2", suite, "globals", "edges")?;
    assert_eq!(reverse["regressions"], 2);
    assert_eq!(reverse["advance"], false);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bounded.json");
    let mut case = rows[0]["case"].clone();
    case["budget"] = json!(4);
    fs::write(&path, json!([case]).to_string())?;
    let path = path.to_str().unwrap();
    let bounded = study("2", path, "all", "globals")?;
    assert_eq!(bounded["cases"][0]["verdict"], "both_missed");
    assert_eq!(bounded["cases"][0]["candidate"]["turns"], 4);
    assert_eq!(bounded["cases"][0]["candidate"]["stop"], "budget");
    let stories = study("2", "tests/study-stories.json", "edges", "globals")?;
    for (i, length) in [2, 4].into_iter().enumerate() {
        let row = &stories["cases"][i];
        assert_eq!(row["verdict"], "equal");
        assert_eq!(row["candidate"]["verified_length"], length);
    }
    assert!(study("1", path, "invalid", "globals").is_err());
    fs::write(path, json!([case, case]).to_string())?;
    assert!(study("1", path, "edges", "globals").is_err());
    Ok(())
}

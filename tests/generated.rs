//! Black-box benchmark. The solver process receives only the story and a fixed horizon.
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::Value;
use std::{
    env, fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

const SOLVER: &str = env!("CARGO_BIN_EXE_invisisolver");

fn check(story: &Path) -> Result<bool> {
    let result = Command::new(SOLVER)
        .arg(story)
        .args(["VICTORY", "22", "1", "--graph", "--compact"])
        .env("RAYON_NUM_THREADS", "1")
        .output()?;
    let reference: Value =
        serde_json::from_slice(&fs::read(story.with_file_name("reference.json"))?)?;
    let Some(plan) = reference["shortest"].as_array() else {
        ensure!(
            reference["blocked"] == true
                && !result.status.success()
                && String::from_utf8_lossy(&result.stderr).contains("no winning policy"),
            "expected no policy"
        );
        return Ok(false);
    };
    ensure!(
        result.status.success(),
        "solver failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = String::from_utf8(result.stdout)?;
    let route = output
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("goal reached: "))
        .context("missing plan")?;
    let commands: Vec<_> = route.split(" / ").collect();
    ensure!(commands.len() == plan.len(), "nonoptimal route {route}");
    let mut frotz = Command::new("/usr/games/dfrotz")
        .args(["-m", "-p"])
        .arg(story)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    writeln!(frotz.stdin.take().unwrap(), "{}", commands.join("\n"))?;
    let replay = frotz.wait_with_output()?;
    ensure!(
        replay.status.success() && String::from_utf8_lossy(&replay.stdout).contains("VICTORY"),
        "dfrotz rejected {route}"
    );
    Ok(true)
}

#[test]
#[ignore = "release CI with dfrotz"]
fn corpus() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let paths = if let Some(paths) = env::var_os("GENERATED_CORPUS") {
        env::split_paths(&paths).collect::<Vec<_>>()
    } else {
        for seed in ["1", "2"] {
            let mut cmd = Command::new(SOLVER);
            cmd.arg("--generate").arg(tmp.path()).args([seed, "1", "3"]);
            if seed == "2" {
                cmd.arg("--blocked");
            }
            ensure!(cmd.status()?.success(), "generation failed");
        }
        vec![tmp.path().to_owned()]
    };
    let mut stories = Vec::new();
    for dir in paths {
        for entry in fs::read_dir(dir)? {
            let case = entry?.path();
            if case.is_dir() {
                stories.extend(["globals.z3", "objects.z3"].map(|name| case.join(name)));
            }
        }
    }
    ensure!(!stories.is_empty(), "empty corpus");
    let done = AtomicUsize::new(0);
    let start = Instant::now();
    let count = stories.len();
    let wins = stories
        .par_iter()
        .map(|story| -> Result<usize> {
            let won = check(story).with_context(|| story.display().to_string())?;
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if n.is_multiple_of(50) || n == count {
                eprintln!(
                    "verified {n}/{count} {:.1} stories/s",
                    n as f64 / start.elapsed().as_secs_f64()
                );
            }
            Ok(usize::from(won))
        })
        .sum::<Result<usize>>()?;
    eprintln!("optimal wins={wins} controls={}", count - wins);
    Ok(())
}

//! Persistent, story-scoped indexes for inspection with SQLite.
use crate::{dis, machine, novelty::World};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let (file, flags) = args.split_first().context("expected database path")?;
    let start = Instant::now();
    let digest = format!("{:x}", Sha256::digest(story));
    let (_, data) = dis::report(story, flags)?;
    let mut db = Connection::open(file)?;
    let tx = db.transaction()?;
    tx.execute_batch("
        CREATE TABLE IF NOT EXISTS grammar(action INTEGER, arity INTEGER, routine INTEGER, form TEXT, PRIMARY KEY(action,arity));
        CREATE TABLE IF NOT EXISTS globals(id INTEGER PRIMARY KEY, address INTEGER, initial INTEGER);
        CREATE TABLE IF NOT EXISTS properties(object INTEGER, property INTEGER, initial BLOB, PRIMARY KEY(object,property));
        CREATE TABLE IF NOT EXISTS story(hash TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS instructions(pc INTEGER, entry INTEGER, block INTEGER, data TEXT, PRIMARY KEY(pc,entry));
        CREATE TABLE IF NOT EXISTS xrefs(symbol TEXT, pc INTEGER, PRIMARY KEY(symbol,pc));
        CREATE TABLE IF NOT EXISTS objects(id INTEGER PRIMARY KEY, name TEXT, parent INTEGER);
        CREATE TABLE IF NOT EXISTS labels(pc INTEGER PRIMARY KEY, name TEXT);
        CREATE TABLE IF NOT EXISTS probes(id INTEGER PRIMARY KEY, report TEXT UNIQUE);
        CREATE VIEW IF NOT EXISTS coverage AS SELECT DISTINCT value AS pc FROM probes,json_each(report,'$.coverage');
        CREATE VIEW IF NOT EXISTS witnesses AS SELECT probes.id AS probe,value AS result FROM probes,json_each(report,'$.results');
    ")?;
    tx.execute(
        "INSERT INTO story SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM story)",
        [&digest],
    )?;
    let hash: String = tx.query_row("SELECT hash FROM story", [], |r| r.get(0))?;
    ensure!(digest == hash, "database belongs to another story");
    for arg in flags {
        if let Some(path) = arg.strip_prefix("--coverage=") {
            let report: Value = serde_json::from_slice(&fs::read(path)?)?;
            ensure!(
                report["story_sha256"] == digest,
                "index requires a matching probe report"
            );
            tx.execute(
                "INSERT OR IGNORE INTO probes(report) VALUES (?)",
                [report.to_string()],
            )?;
        }
    }
    let vm = machine(story, 1);
    if let Ok(tables) = crate::syntax::parse(story, vm.entries()) {
        let grammar = crate::syntax::report(&tables, vm.entries().len());
        for form in grammar["forms"].as_array().unwrap() {
            tx.execute(
                "INSERT OR REPLACE INTO grammar VALUES (?,?,?,?)",
                params![
                    form["action"].as_i64(),
                    form["arity"].as_i64(),
                    form["routine"].as_i64(),
                    form.to_string()
                ],
            )?;
        }
    }
    for id in 0..240 {
        let address = vm.globals_base() + 2 * id;
        tx.execute(
            "INSERT OR REPLACE INTO globals VALUES (?,?,?)",
            params![
                id as i64,
                address as i64,
                u16::from_be_bytes(story[address..address + 2].try_into()?)
            ],
        )?;
    }
    if let Ok(world) = World::read(story) {
        for (i, obj) in world.objects.as_chunks::<9>().0.iter().enumerate() {
            let id = (i + 1) as u16;
            for (prop, value) in crate::grammar::properties(story, crate::entry(story, id as u8)) {
                tx.execute(
                    "INSERT OR REPLACE INTO properties VALUES (?,?,?)",
                    params![id, prop, value],
                )?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO objects VALUES (?,?,?)",
                params![id, vm.get_object_name(id), obj[4]],
            )?;
        }
    }
    {
        let mut insert = tx.prepare("INSERT OR REPLACE INTO instructions VALUES (?,?,?,?)")?;
        for i in data["instructions"].as_array().unwrap() {
            let pc = i["pc"].as_i64().unwrap();
            if let Some(label) = i["label"].as_str() {
                tx.execute(
                    "INSERT OR REPLACE INTO labels VALUES (?,?)",
                    params![pc, label],
                )?;
            }
            insert.execute(params![
                pc,
                i["entry"].as_i64(),
                i["block"].as_i64(),
                i.to_string()
            ])?;
        }
        let mut reference = tx.prepare("INSERT OR IGNORE INTO xrefs VALUES (?,?)")?;
        for (name, pcs) in data["xrefs"].as_object().unwrap() {
            for pc in pcs.as_array().unwrap() {
                reference.execute(params![name, pc.as_i64()])?;
            }
        }
    }
    let count: i64 = tx.query_row("SELECT count(*) FROM instructions", [], |r| r.get(0))?;
    tx.commit()?;
    println!(
        "{}",
        json!({"story_sha256":digest,"instructions":count,"seconds":start.elapsed().as_secs_f64()})
    );
    Ok(())
}

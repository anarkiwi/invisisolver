//! Incremental bounded planning over the generator's finite-domain model.
use super::Game;
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{BufRead, BufReader, BufWriter, Write},
    process::{Command, Stdio},
};

fn extend(game: &Game, t: usize, out: &mut impl Write) -> Result<()> {
    let next = t + 1;
    let mut writers = vec![Vec::new(); game.initial.len()];
    for v in 0..writers.len() {
        writeln!(out, "(declare-const s{next}_{v} Int)")?;
    }
    writeln!(out, "(declare-const a{t} Int)")?;
    writeln!(
        out,
        "(assert (and (<= 0 a{t}) (< a{t} {})))",
        game.actions.len()
    )?;
    for (id, action) in game.actions.iter().enumerate() {
        write!(out, "(assert (=> (= a{t} {id}) (and true")?;
        for &(v, val) in &action.guard {
            write!(out, " (= s{t}_{v} {val})")?;
        }
        for &(v, val) in &action.set {
            writers[v].push(id);
            write!(out, " (= s{next}_{v} {val})")?;
        }
        writeln!(out, ")))")?;
    }
    for (v, ids) in writers.iter().enumerate() {
        write!(out, "(assert (or (= s{next}_{v} s{t}_{v})")?;
        for id in ids {
            write!(out, " (= a{t} {id})")?;
        }
        writeln!(out, "))")?;
    }
    Ok(())
}

fn query(
    game: &Game,
    bound: usize,
    mut out: impl Write,
    mut input: impl BufRead,
) -> Result<Option<Vec<usize>>> {
    writeln!(out, "(set-logic QF_LIA)")?;
    for (v, val) in game.initial.iter().enumerate() {
        writeln!(out, "(define-fun s0_{v} () Int {val})")?;
    }
    let mut line = String::new();
    for t in 0..=bound {
        writeln!(out, "(push 1)")?;
        for &(v, val) in &game.goal {
            writeln!(out, "(assert (= s{t}_{v} {val}))")?;
        }
        writeln!(out, "(check-sat)")?;
        out.flush()?;
        line.clear();
        input.read_line(&mut line)?;
        match line.trim() {
            "sat" => {
                let mut plan = Vec::with_capacity(t);
                for step in 0..t {
                    writeln!(out, "(get-value (a{step}))")?;
                    out.flush()?;
                    line.clear();
                    input.read_line(&mut line)?;
                    let id = line
                        .trim()
                        .strip_prefix(&format!("((a{step} "))
                        .and_then(|s| s.strip_suffix("))"))
                        .context("invalid Z3 model")?
                        .parse::<usize>()?;
                    ensure!(id < game.actions.len(), "invalid Z3 action");
                    plan.push(id);
                }
                return Ok(Some(plan));
            }
            "unsat" if t < bound => {
                writeln!(out, "(pop 1)")?;
                extend(game, t, &mut out)?;
            }
            "unsat" => return Ok(None),
            _ => bail!("unexpected Z3 reply at depth {t}: {line:?}"),
        }
    }
    unreachable!()
}

pub(super) fn shortest(game: &Game, bound: usize) -> Result<Option<Vec<usize>>> {
    let mut z3 = Command::new("z3")
        .args(["-in", "-smt2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("starting Z3")?;
    let result = query(
        game,
        bound,
        BufWriter::new(z3.stdin.take().unwrap()),
        BufReader::new(z3.stdout.take().unwrap()),
    );
    let status = z3.wait()?;
    let plan = result?;
    ensure!(status.success(), "Z3 exited with {status}");
    Ok(plan)
}

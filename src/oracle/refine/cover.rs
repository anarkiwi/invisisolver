//! Minimum separating byte sets for observed counterexamples.
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    io::{BufWriter, Write},
    process::{Command, Stdio},
};

pub(super) fn minimum(clauses: &[Vec<usize>]) -> Result<Vec<usize>> {
    let mut rows: Vec<BTreeSet<_>> = clauses
        .iter()
        .map(|c| c.iter().copied().collect())
        .collect();
    rows.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    rows.dedup();
    let mut core: Vec<BTreeSet<usize>> = Vec::new();
    for row in rows {
        ensure!(!row.is_empty(), "counterexample has no separating byte");
        if !core.iter().any(|c| c.is_subset(&row)) {
            core.push(row);
        }
    }
    let offsets: BTreeSet<_> = core.iter().flatten().copied().collect();
    if offsets.is_empty() {
        return Ok(Vec::new());
    }
    let n = offsets.len();
    let mut z3 = Command::new("z3")
        .args(["-in", "-smt2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("starting Z3")?;
    let mut out = BufWriter::new(z3.stdin.take().unwrap());
    writeln!(out, "(define-fun p0 () Int 1)")?;
    for (i, x) in offsets.iter().enumerate() {
        writeln!(out, "(declare-const x{x} Bool)")?;
        writeln!(out, "(define-fun p{} () Int (* 2 p{i}))", i + 1)?;
    }
    for row in &core {
        write!(out, "(assert (or")?;
        for x in row {
            write!(out, " x{x}")?;
        }
        writeln!(out, "))")?;
    }
    // Cost is cardinality times 2^n minus the selection mask, lowest address first.
    write!(out, "(minimize (+")?;
    for (i, x) in offsets.iter().rev().enumerate() {
        write!(out, " (ite x{x} (- p{n} p{i}) 0)")?;
    }
    writeln!(out, "))\n(check-sat)")?;
    write!(out, "(get-value (")?;
    for x in &offsets {
        write!(out, " x{x}")?;
    }
    writeln!(out, "))")?;
    out.flush()?;
    drop(out);
    let output = z3.wait_with_output()?;
    let reply = String::from_utf8(output.stdout)?;
    let mut words = reply
        .split(['(', ')', ' ', '\n', '\t', '\r'])
        .filter(|s| !s.is_empty());
    ensure!(
        output.status.success() && words.next() == Some("sat"),
        "Z3 failed: {reply}"
    );
    let mut chosen = Vec::new();
    for x in offsets {
        ensure!(
            words.next() == Some(format!("x{x}").as_str()),
            "missing Z3 offset {x}"
        );
        match words.next() {
            Some("true") => chosen.push(x),
            Some("false") => (),
            _ => anyhow::bail!("invalid Z3 assignment for {x}"),
        }
    }
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimum_then_lowest_offsets() -> Result<()> {
        let mut clauses = vec![
            vec![2, 1],
            vec![2, 3],
            vec![3, 4],
            vec![4, 1],
            vec![3, 1, 2],
            vec![2, 1, 1],
        ];
        assert_eq!(minimum(&clauses)?, [1, 3]);
        clauses.reverse();
        assert_eq!(minimum(&clauses)?, [1, 3]);
        assert_eq!(minimum(&[vec![1, 9], vec![2, 9], vec![4]])?, [4, 9]);
        assert!(minimum(&[])?.is_empty());
        assert!(minimum(&[vec![]]).is_err());
        Ok(())
    }
}

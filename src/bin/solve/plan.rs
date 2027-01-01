//! Bounded guarded assignment with explanatory frame axioms.
use super::*;
use std::{
    io::{BufWriter, Write},
    process::Command,
};
type Step<'a> = (&'a Rule, &'a String);
// A transition that consumes a value no writer produces can occur at most once.
// Group such transitions by the consumed fact, including mutually exclusive rewards.
type Groups = BTreeMap<(usize, u8), Vec<usize>>;
fn capacities(rules: &[Step<'_>]) -> Option<Groups> {
    let produced: BTreeSet<_> = rules
        .iter()
        .flat_map(|(r, _)| r.writes.iter().copied())
        .collect();
    let mut candidates = BTreeMap::<_, Vec<usize>>::new();
    let mut left = BTreeSet::new();
    for (k, (r, _)) in rules.iter().enumerate().filter(|(_, (r, _))| r.gain > 0) {
        left.insert(k);
        for &(a, v) in &r.guard {
            if !produced.contains(&(a, v)) && r.writes.iter().any(|w| w.0 == a) {
                candidates.entry((a, v)).or_default().push(k);
            }
        }
    }
    let mut bound = BTreeMap::new();
    while !left.is_empty() {
        let (&key, group) = candidates
            .iter()
            .max_by_key(|(_, group)| group.iter().filter(|k| left.contains(*k)).count())?;
        let actions: Vec<_> = group.iter().copied().filter(|k| left.remove(k)).collect();
        if actions.is_empty() {
            return None;
        }
        bound.insert(key, actions);
    }
    Some(bound)
}

fn generate(
    out: &mut impl Write,
    start: &[u8],
    score: i16,
    rules: &[Step<'_>],
    turns: usize,
    goal: i16,
) -> Result<()> {
    let mut writers = BTreeMap::<usize, Vec<usize>>::new();
    for (k, (rule, _)) in rules.iter().enumerate() {
        for &(cell, _) in &rule.writes {
            writers.entry(cell).or_default().push(k);
        }
    }
    writeln!(out, "(set-logic QF_LIA)\n(define-fun s0 () Int {score})")?;
    for &cell in writers.keys() {
        writeln!(out, "(define-fun x{cell}_0 () Int {})", start[cell])?;
    }
    for (id, (_, line)) in rules.iter().enumerate() {
        writeln!(out, "; {id} {}", serde_json::to_string(line)?)?;
    }
    let mut mandatory = Vec::new();
    let mut slack = i64::MAX;
    if let Some(bounds) = capacities(rules) {
        let reward = |group: &Vec<usize>| {
            group
                .iter()
                .map(|&k| i64::from(rules[k].0.gain))
                .max()
                .unwrap()
        };
        let maximum = i64::from(score) + bounds.values().map(reward).sum::<i64>();
        eprintln!("Sampled one-use score bound {maximum}");
        slack = maximum - i64::from(goal);
        if slack < 0 {
            writeln!(out, "; Necessary condition from irreversible facts")?;
            for (&(cell, value), actions) in &bounds {
                writeln!(out, "; rule IDs {actions:?}")?;
                writeln!(
                    out,
                    "(declare-const g{cell}_{value} Int)\n(assert (<= g{cell}_{value} {}))",
                    reward(actions)
                )?;
            }
            write!(out, "(assert (>= (+ 0 s0")?;
            for (cell, value) in bounds.keys() {
                write!(out, " g{cell}_{value}")?;
            }
            writeln!(out, ") {goal}))\n(check-sat)")?;
            return Ok(());
        }
        for group in bounds.values() {
            let needed = reward(group) - slack;
            if needed > 0 {
                mandatory.push(
                    group
                        .iter()
                        .copied()
                        .filter(|&k| i64::from(rules[k].0.gain) >= needed)
                        .collect::<Vec<_>>(),
                );
            }
        }
    }
    let mut available: BTreeSet<(usize, u8)> = start.iter().copied().enumerate().collect();
    let progress = ProgressBar::new(turns as u64).with_style(ProgressStyle::with_template(
        "SMT {pos}/{len} turns {per_sec}",
    )?);
    for t in 0..turns {
        let n = t + 1;
        let halt = rules.len();
        let active: Vec<_> = rules
            .iter()
            .map(|(r, _)| {
                i64::from(r.gain) >= -slack && r.guard.iter().all(|fact| available.contains(fact))
            })
            .collect();
        writeln!(out, "(declare-const a{t} Int)\n(declare-const s{n} Int)")?;
        write!(out, "(assert (or (= a{t} {halt})")?;
        for (k, (r, _)) in rules.iter().enumerate() {
            if active[k] {
                write!(out, " (= a{t} {k})")?;
                available.extend(r.writes.iter().copied());
            }
        }
        writeln!(out, "))")?;
        for &cell in writers.keys() {
            writeln!(out, "(declare-const x{cell}_{n} Int)")?;
        }
        if t > 0 {
            writeln!(out, "(assert (=> (= a{} {halt}) (= a{t} {halt})))", t - 1)?;
        }
        writeln!(
            out,
            "(assert (=> (= a{t} {halt}) (and (>= s{t} {goal}) (= s{n} s{t}))))"
        )?;
        for (k, (r, _)) in rules.iter().enumerate() {
            if !active[k] {
                continue;
            }
            write!(
                out,
                "(assert (=> (= a{t} {k}) (and (= s{n} (+ s{t} {}))",
                r.gain
            )?;
            for &(cell, value) in &r.guard {
                if writers.contains_key(&cell) {
                    write!(out, " (= x{cell}_{t} {value})")?;
                } else if start[cell] != value {
                    write!(out, " false")?;
                }
            }
            for &(cell, value) in &r.writes {
                write!(out, " (= x{cell}_{n} {value})")?;
            }
            if r.terminal {
                write!(out, " (>= s{n} {goal})")?;
            }
            write!(out, " (< s{t} {goal})")?;
            writeln!(out, ")))")?;
        }
        for (cell, choices) in &writers {
            write!(out, "(assert (or (= x{cell}_{n} x{cell}_{t})")?;
            for k in choices {
                if !active[*k] {
                    continue;
                }
                write!(out, " (= a{t} {k})")?;
            }
            writeln!(out, "))")?;
        }
        progress.inc(1);
    }
    progress.finish();
    for group in mandatory {
        write!(out, "(assert (or")?;
        for k in group {
            for t in 0..turns {
                write!(out, " (= a{t} {k})")?;
            }
        }
        writeln!(out, "))")?;
    }
    writeln!(out, "(assert (>= s{turns} {goal}))\n(check-sat)")?;
    for t in 0..turns {
        writeln!(out, "(get-value (a{t}))")?;
    }
    Ok(())
}
pub(super) fn solve<'a>(
    initial: &Snapshot,
    program: &Program,
    table: &'a BTreeMap<Rule, String>,
    opts: &Options,
) -> Result<Vec<Step<'a>>> {
    let rules: Vec<_> = table.iter().collect();
    let query = opts.query.as_ref().ok_or("missing --query")?;
    let mut out = BufWriter::new(fs::File::create(query)?);
    generate(
        &mut out,
        &initial.memory(),
        initial.score(program).ok_or("missing score")?,
        &rules,
        opts.turns,
        opts.score,
    )?;
    out.flush()?;
    eprintln!(
        "Solving {} turns, best one-turn gain {:?}",
        opts.turns,
        table.keys().map(|r| r.gain).max()
    );
    let run = Command::new("z3").arg("-smt2").arg(query).output()?;
    let answers = String::from_utf8(run.stdout)?;
    let mut lines = answers.lines();
    match lines.next() {
        Some("sat") if run.status.success() => {}
        Some("unsat") => return Err("unsat within the sampled rules and turn bound".into()),
        other => {
            return Err(format!("Z3 {other:?} {}", String::from_utf8_lossy(&run.stderr)).into());
        }
    }
    let mut path = vec![];
    for t in 0..opts.turns {
        let k = lines
            .next()
            .and_then(|l| l.strip_prefix(&format!("((a{t} ")))
            .and_then(|l| l.strip_suffix("))"))
            .ok_or("invalid Z3 output")?
            .parse::<usize>()?;
        if k == rules.len() {
            break;
        }
        path.push(*rules.get(k).ok_or("invalid rule id")?);
    }
    Ok(path)
}

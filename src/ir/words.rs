//! Pure entry-block word equations with SSA load-time memory versions.
use super::{Atom, Function, Op, Program};
use anyhow::{Context, Result};
use egg::{AstSize, Extractor, Pattern, Rewrite, Runner, Searcher, SymbolLang};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) fn rewrites() -> Result<Vec<Rewrite<SymbolLang, ()>>> {
    include_str!("word.rules")
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let (left, right) = line.split_once(" => ").context("bad equation")?;
            Rewrite::new(
                format!("word-{i}"),
                left.parse::<Pattern<SymbolLang>>()?,
                right.parse::<Pattern<SymbolLang>>()?,
            )
            .map_err(anyhow::Error::msg)
        })
        .collect()
}

fn atom(
    f: &Function,
    v: Atom,
    inputs: &[String],
    stored: &BTreeMap<u8, Vec<(usize, String)>>,
) -> Option<String> {
    let child = |v| atom(f, v, inputs, stored);
    match v {
        Atom::Word(n) => Some(n.to_string()),
        Atom::Input(i) => inputs.get(usize::from(i)).cloned(),
        Atom::Global { at, slot } => {
            let memory = stored
                .get(&slot)
                .and_then(|writes| writes.iter().rev().find(|(pc, _)| *pc < at))
                .map_or("mem", |(_, s)| s.as_str());
            Some(format!("(select {memory} {slot})"))
        }
        Atom::Ref(i) => {
            let expr = &f.defs[&i];
            let op = match expr.op {
                Op::Add => "bvadd",
                Op::Sub => "bvsub",
                Op::Mul => "bvmul",
                Op::SignedGt => "bvsgt",
                Op::SignedLt => "bvslt",
                Op::EqAny => "=",
                Op::Zero => return Some(format!("(= {} zero)", child(expr.args[0])?)),
                _ => return None,
            };
            let &[a, b] = expr.args.as_slice() else {
                return None;
            };
            Some(format!("({op} {} {})", child(a)?, child(b)?))
        }
        Atom::Result(_) => None,
    }
}

fn prefix(f: &Function, inputs: &[String]) -> Vec<(usize, String)> {
    let mut stored = BTreeMap::<u8, Vec<(usize, String)>>::new();
    let mut terms = vec![];
    for &pc in &f.blocks[&f.entry] {
        for e in f.effects.iter().filter(|e| e.pc == pc) {
            let Op::StoreGlobal(slot) = e.op else {
                return terms;
            };
            let Some(value) = atom(f, e.args[0], inputs, &stored) else {
                return terms;
            };
            let mem = format!("(store mem {slot} {value})");
            terms.push((pc, format!("(select {mem} {slot})")));
            stored.entry(slot).or_default().push((pc, mem));
        }
        if let Some(test) = f.tests.get(&pc)
            && let Some(expr) = atom(f, test.value, inputs, &stored)
        {
            terms.push((pc, expr));
        }
    }
    terms
}

fn argument(f: &Function, v: Atom) -> String {
    match v {
        Atom::Word(n) => n.to_string(),
        Atom::Input(i) => format!("arg{i}"),
        Atom::Global { slot, at } => format!("g{slot}@{at}"),
        Atom::Ref(i) => {
            let e = &f.defs[&i];
            if let (Op::Property, [obj, Atom::Word(slot)]) = (&e.op, e.args.as_slice()) {
                format!("(property@{} {} {slot})", e.pc, argument(f, *obj))
            } else {
                format!("ref{i}")
            }
        }
        Atom::Result(pc) => format!("result@{pc}"),
    }
}

pub(super) fn report(program: &Program) -> Result<Value> {
    let rules = rewrites()?;
    let precondition: Pattern<SymbolLang> = "(= (select mem ?key) ?value)".parse()?;
    let mut rows = vec![];
    for (&caller, f) in program {
        for call in &f.effects {
            let [Atom::Word(addr), args @ ..] = call.args.as_slice() else {
                continue;
            };
            let root = 2 * usize::from(*addr);
            if call.op != Op::Call || args.is_empty() {
                continue;
            }
            let Some(target) = program.get(&root) else {
                continue;
            };
            let inputs = target
                .defaults
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    args.get(i)
                        .map_or_else(|| n.to_string(), |&v| argument(f, v))
                })
                .collect::<Vec<_>>();
            let terms = prefix(target, &inputs);
            if terms.is_empty() {
                continue;
            }
            let mut runner = Runner::<SymbolLang, (), ()>::default();
            for (_, expr) in &terms {
                runner = runner.with_expr(&expr.parse()?);
            }
            let result = runner.run(&rules);
            let graph = &result.egraph;
            let extract = Extractor::new(graph, AstSize);
            for ((pc, original), &id) in terms.iter().zip(&result.roots) {
                let mut best = extract.find_best(id).1.to_string();
                if let Some(m) = precondition.search_eclass(graph, graph.find(id)) {
                    let [k, v] = ["?key", "?value"].map(|var| {
                        extract
                            .find_best(m.substs[0][var.parse().unwrap()])
                            .1
                            .to_string()
                    });
                    best = format!("(= (select mem {k}) {v})");
                }
                rows.push(json!({"caller":caller,"site":call.pc,"callee":root,"pc":pc,"original":original,"normalized":best}));
            }
        }
    }
    Ok(json!({"equations":rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{View, program};

    #[test]
    fn binds_actual_and_normalizes_later_test() -> Result<()> {
        let data = std::fs::read("target/zork1.z3")?;
        let vm = crate::machine(&data, 1);
        let (functions, _) = program(
            &vm,
            &data,
            &[39106],
            &BTreeMap::new(),
            Some(View::Equations),
        )?;
        let result = report(&functions)?;
        let at = |pc: u64| {
            result["equations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["site"] == 39119 && r["pc"] == pc)
                .unwrap()
        };
        assert_eq!(
            at(39025)["normalized"],
            "(bvadd (select mem 1) (property@39111 arg0 13))"
        );
        assert_eq!(
            at(39029)["normalized"],
            "(= (select mem 1) (bvsub 350 (property@39111 arg0 13)))"
        );
        Ok(())
    }

    #[test]
    fn reads_keep_their_original_version() {
        let f = Function::default();
        let stored = BTreeMap::from([(1, vec![(100, "after".to_owned())])]);
        let read = |at| atom(&f, Atom::Global { slot: 1, at }, &[], &stored).unwrap();
        assert_eq!(read(100), "(select mem 1)");
        assert_eq!(read(101), "(select after 1)");
    }
}

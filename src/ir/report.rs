//! Focused views of lifted routines.
use super::*;
use anyhow::Context;
use std::fmt::Write;

pub(super) fn coverage(
    functions: &Program,
    opaque: usize,
    summaries: &BTreeMap<usize, Summary>,
    trace: &Value,
) -> Value {
    let indirect = summaries
        .values()
        .flat_map(|s| &s.indirect)
        .collect::<BTreeSet<_>>();
    let unknown = summaries
        .values()
        .flat_map(|s| &s.unknown)
        .collect::<BTreeSet<_>>();
    let observed = indirect
        .iter()
        .filter(|pc| trace["indirect_calls"].get(pc.to_string()).is_some())
        .count();
    let mut conditions = condition::Conditions::new(functions);
    let mut alternatives = 0;
    for (&base, f) in functions {
        for e in &f.effects {
            let id = conditions.local(base, e.pc);
            alternatives += usize::from(conditions.alternatives(id));
        }
    }
    let mut stats = json!({
        "effects_with_alternatives":alternatives,"condition_nodes":conditions.size(),
        "lifted":functions.len(),"opaque":opaque,
        "instructions":functions.values().flat_map(|f|f.blocks.values()).map(Vec::len).sum::<usize>(),
        "effects":functions.values().map(|f|f.effects.len()).sum::<usize>(),
        "unknown_sites":unknown.len(),"indirect_sites":indirect.len(),"observed_indirect_sites":observed,
        "incomplete_summaries":summaries.values().filter(|s|!s.unknown.is_empty()).count()
    });
    if !trace.is_null() {
        let checks = &trace["checks"];
        let count = |key: &str| {
            checks[key]
                .as_object()
                .unwrap()
                .values()
                .filter_map(Value::as_u64)
                .sum::<u64>()
        };
        stats["replay"] = json!({"turns":trace["turns"].as_array().unwrap().len()-1,
            "verified":count("verified"),"unchecked":count("unsupported"),
            "mismatches":checks["mismatches"].as_array().unwrap().len(),
            "timer_candidates":trace["timer_candidates"].as_array().unwrap().len()});
    }
    stats
}

pub(super) fn explain(functions: &Program, pc: usize, trace: &Value) -> Result<Value> {
    let mut rows = BTreeMap::new();
    let mut conditions = condition::Conditions::new(functions);
    let mut formulas = Vec::new();
    for (&base, f) in functions {
        let effects = f.effects.iter().filter(|e| e.pc == pc).collect::<Vec<_>>();
        if effects.is_empty() {
            continue;
        }
        let mut pending = effects
            .iter()
            .flat_map(|e| e.args.iter().copied())
            .collect::<Vec<_>>();
        let guards = f
            .guards
            .get(&pc)
            .into_iter()
            .flatten()
            .map(|&(at, required)| {
                let value = f.tests[&at].value;
                pending.push(value);
                json!({"pc":at,"nonzero":required,"value":value})
            })
            .collect::<Vec<_>>();
        let mut defs = BTreeMap::new();
        let mut producers = BTreeMap::new();
        while let Some(v) = pending.pop() {
            match v {
                Atom::Ref(id) if defs.insert(id, &f.defs[&id]).is_none() => {
                    pending.extend(&f.defs[&id].args)
                }
                Atom::Result(at) if !producers.contains_key(&at) => {
                    let source = f
                        .effects
                        .iter()
                        .find(|e| e.pc == at)
                        .context("missing result producer")?;
                    producers.insert(at, source);
                    pending.extend(&source.args);
                }
                _ => {}
            }
        }
        let local = conditions.local(base, pc);
        formulas.push(local);
        let mut callers = Vec::new();
        for (&caller, g) in functions {
            for call in g.effects.iter().filter(|e| {
                e.op == Op::Call && matches!(e.args[0], Atom::Word(n) if 2 * usize::from(n) == base)
            }) {
                let condition = conditions.through(caller, call.pc, pc);
                formulas.extend(condition);
                callers.push(json!({"routine":caller,"pc":call.pc,"condition":condition}));
            }
        }
        rows.insert(
            base,
            json!({"effects":effects,"guards":guards,"defs":defs,"producers":producers,
                "condition":local,"callers":callers}),
        );
    }
    ensure!(
        !rows.is_empty(),
        "no lifted effect at {pc:#x} among selected routines"
    );
    Ok(
        json!({"pc":pc,"routines":rows,"nodes":conditions.export(formulas),"verified":trace["checks"]["verified_at"][pc.to_string()]}),
    )
}

pub(super) fn dot(functions: &Program, roots: &[usize]) -> Result<String> {
    let mut out = String::from("digraph ir {\nnode [shape=box,fontname=monospace];\n");
    for root in roots {
        let f = functions.get(root).context("cannot graph opaque routine")?;
        writeln!(
            out,
            "subgraph cluster_{root} {{ label=\"routine {root:#x}\";"
        )?;
        for (&block, pcs) in &f.blocks {
            let pc = *pcs.last().unwrap();
            let mut label = format!("{block:#x}\\l");
            for at in pcs {
                for (id, d) in f.defs.iter().filter(|(_, e)| e.pc == *at) {
                    write!(label, "%{id} = {:?} {:?}\\l", d.op, d.args)?;
                }
                for e in f.effects.iter().filter(|e| e.pc == *at) {
                    write!(label, "{at:#x} {:?} {:?}\\l", e.op, e.args)?;
                }
            }
            let test = f.tests.get(&pc);
            if let Some(t) = test {
                write!(label, "test {:?}\\l", t.value)?;
            }
            let node = format!("r{root}b{block}");
            writeln!(out, "{node} [label=\"{}\"];", label.replace('"', "\\\""))?;
            let edges = std::iter::once((&f.exits[&block], test.map(|t| !t.nonzero)))
                .chain(test.map(|t| (&t.taken, Some(t.nonzero))));
            for (edge, condition) in edges {
                let name = match condition {
                    Some(true) => "nonzero",
                    Some(false) => "zero",
                    None => "",
                };
                let target = if let Edge::Pc(to) = edge {
                    format!("r{root}b{to}")
                } else {
                    let end = format!("{node}end{name}");
                    writeln!(out, "{end} [shape=oval,label=\"{edge:?}\"];")?;
                    end
                };
                writeln!(out, "{node} -> {target} [label=\"{name}\"];")?;
            }
        }
        out.push_str("}\n");
    }
    out.push_str("}\n");
    Ok(out)
}

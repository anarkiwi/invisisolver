//! Concrete witnesses for ZIL dispatch and persistent accesses at a prompt.
use crate::{Goal, Outcome, advance, graph, machine, syntax};
use anyhow::{Result, bail};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    time::Instant,
};

pub fn report(story: &[u8], commands: &[String]) -> Result<Value> {
    let start = Instant::now();
    let mut vm = machine(story, 1);
    let tables = syntax::parse(story, vm.entries())?;
    let mut result = crate::causal::handlers(story, &vm, &tables);
    result["objects"] = crate::causal::objects(story, &vm, &tables.directions)?;

    let mut handlers = HashMap::<usize, Vec<usize>>::new();
    for (id, &routine) in tables.actions.iter().enumerate() {
        handlers.entry(routine).or_default().push(id);
    }
    let mut inputs = BTreeSet::new();
    if commands.is_empty() {
        for &(verb, row) in &tables.rows {
            if row[0] != 0 {
                continue;
            }
            let mut words = vec![tables.verbs[&verb][0]];
            if row[1] != 0 {
                let Some(names) = tables.preps.get(&row[1]) else {
                    continue;
                };
                words.push(names[0]);
            }
            inputs.insert(words.join(" "));
        }
        inputs.extend(tables.directions.values().map(|names| names[0].to_owned()));
    } else {
        inputs.extend(commands.iter().cloned());
    }
    let goal = Goal::Pc(usize::MAX);
    let Outcome::Next(state) = advance(&mut vm, &goal, false)? else {
        bail!("no initial prompt")
    };
    let inputs: Vec<_> = inputs.into_iter().collect();
    let mut reads = BTreeSet::new();
    let mut writes = BTreeSet::new();
    let mut probes = Vec::new();
    let mut updates = BTreeSet::new();
    let mut random = BTreeSet::new();
    let mut workers: Vec<_> = (0..rayon::current_num_threads().min(inputs.len()))
        .map(|_| machine(story, 1))
        .collect();
    for chunk in inputs.chunks(workers.len().max(1)) {
        let observations = workers
            .par_iter_mut()
            .zip(chunk)
            .map(|(worker, cmd)| {
                let mut runs = graph::observe(worker, &state, cmd, &goal, false, true)?;
                Ok(runs.pop().unwrap())
            })
            .collect::<Result<Vec<_>>>()?;
        for (cmd, run) in chunk.iter().zip(observations) {
            let c = run.choices;
            reads.extend(run.reads.iter().copied());
            writes.extend(run.writes.iter().map(|&(a, _)| a));
            updates.extend(c.updates.iter().copied());
            random.extend(c.draws.iter().map(|&(pc, n, _)| (pc, n)));
            let dispatch = c
                .calls
                .iter()
                .filter_map(|&(site, routine)| {
                    handlers
                        .get(&routine)
                        .map(|ids| json!({"site":site,"routine":routine,"actions":ids}))
                })
                .collect::<Vec<_>>();
            let changes = run
                .writes
                .into_iter()
                .filter(|&(a, v)| state.memory[a] != v)
                .collect::<Vec<_>>();
            probes.push(json!({"command":cmd,"dispatch":dispatch,"reads":run.reads,"changes":changes,"updates":c.updates,"random":c.draws}));
        }
        eprintln!(
            "probes={}/{} {:.0} turns/s",
            probes.len(),
            inputs.len(),
            probes.len() as f64 / start.elapsed().as_secs_f64()
        );
    }
    result["observed"] = json!({"probes":probes,"random_sites":random,"global_updates":updates,"read_write_overlap":reads.intersection(&writes).collect::<Vec<_>>()});
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatch_witnesses() -> Result<()> {
        for (name, cmds) in [
            ("zork1", vec![]),
            ("suspended", vec!["poet,w".into(), "poet,west".into()]),
        ] {
            let report = report(&std::fs::read(format!("target/{name}.z3"))?, &cmds)?;
            let observed = &report["observed"];
            let probes = observed["probes"].as_array().unwrap();
            assert!(
                probes
                    .iter()
                    .any(|p| !p["dispatch"].as_array().unwrap().is_empty())
            );
            assert!(
                !observed["read_write_overlap"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            if name == "suspended" {
                assert_eq!(probes[0]["dispatch"], probes[1]["dispatch"]);
            }
        }
        Ok(())
    }
}

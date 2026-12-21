use super::{Experiment, State, Trial, Vm, progress};
use crate::{World, entry};
use anyhow::{Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn describe(vm: &Vm, mem: &[u8], fields: &BTreeSet<usize>) -> Result<Vec<Value>> {
    let mut names = BTreeMap::new();
    let objects = World::read(mem)?.objects.len() / 9;
    for id in 1..=objects as u8 {
        let at = entry(mem, id);
        let name = vm.get_object_name(id.into());
        for (i, kind) in [
            "attr0", "attr1", "attr2", "attr3", "parent", "sibling", "child",
        ]
        .iter()
        .enumerate()
        {
            if fields.contains(&(at + i)) {
                names.insert(at + i, json!({"object":id,"name":name,"field":kind}));
            }
        }
        for (p, b) in crate::grammar::properties(mem, at) {
            let start = b.as_ptr() as usize - mem.as_ptr() as usize;
            for &x in fields.range(start..start + b.len()) {
                names.insert(
                    x,
                    json!({"object":id,"name":name,"property":p,"byte":x-start}),
                );
            }
        }
    }
    let g = vm.globals_base();
    Ok(fields
        .iter()
        .map(|&x| {
            let mut descriptor = names.remove(&x).unwrap_or_else(|| {
                if (g..g + 480).contains(&x) {
                    json!({"global":(x-g)/2,"byte":(x-g)%2})
                } else {
                    json!({})
                }
            });
            descriptor["address"] = json!(x);
            descriptor
        })
        .collect())
}

impl Experiment<'_> {
    pub(super) fn graph(
        &self,
        trials: &[Trial],
        fields: &BTreeSet<usize>,
        fresh: impl Fn() -> Vm + Sync + Send,
    ) -> Result<Value> {
        let step = progress("project", trials.len());
        let project = |state: &State| fields.iter().map(|&x| state.memory[x]).collect::<Vec<u8>>();
        let original = self.states.iter().map(project).collect::<Vec<_>>();
        let paths = trials
            .par_iter()
            .map_init(&fresh, |vm, trial| -> Result<_> {
                let mut path = vec![];
                let check = self.run(vm, trial.swap, |_, s| path.push(project(s)))?;
                ensure!(
                    check.result == trial.result && check.turns == trial.turns,
                    "unstable replay"
                );
                step();
                Ok(path)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut nodes = BTreeMap::new();
        let mut edges = BTreeMap::<_, [usize; 3]>::new();
        let ids = self
            .commands
            .iter()
            .map(|cmd| self.commands.iter().position(|a| a == cmd).unwrap() + 1)
            .collect::<Vec<_>>();
        let mut paths_by_trial = Vec::new();
        let base = Trial {
            swap: super::Swap(0, 0),
            turns: original.len(),
            retries: vec![],
            result: "win",
        };
        for (trial, suffix) in std::iter::once((&base, &original)).chain(trials.iter().zip(&paths))
        {
            let mut path = Vec::new();
            for values in original[..trial.swap.0].iter().chain(suffix) {
                let next = nodes.len() + 2;
                path.push(*nodes.entry(values).or_insert(next));
            }
            let outcome = match trial.result {
                "win" => 0,
                "terminal" => 1,
                _ => 2,
            };
            if outcome != 2 {
                path.push(outcome);
            }
            for (i, link) in path.windows(2).enumerate() {
                edges
                    .entry((link[0], ids[trial.swap.index(i)], link[1]))
                    .or_default()[outcome] += 1;
            }
            paths_by_trial.push(path);
        }
        let mut values = vec![None; nodes.len() + 2];
        for (v, i) in nodes {
            values[i] = Some(v);
        }
        let edges = edges
            .into_iter()
            .map(|((i, a, j), counts)| json!([i, a, j, counts]))
            .collect::<Vec<_>>();
        Ok(
            json!({"fields":describe(&fresh(),&self.states[0].memory,fields)?,"nodes":values,"edges":edges,"paths":paths_by_trial}),
        )
    }
}

use super::{Experiment, State, Swap, Trial, Verdict, Vm, progress};
use crate::{World, entry};
use anyhow::Result;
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

// V3 dynamic memory is bounded by the 16-bit static memory base.
impl Experiment<'_> {
    pub(super) fn delta(&self, before: &State, after: &State) -> Vec<(u16, u8)> {
        let mut changes = Vec::new();
        for range in [&self.objects, &self.globals] {
            let a = &before.memory[range.clone()];
            let b = &after.memory[range.clone()];
            for (block, (xs, ys)) in a.chunks(16).zip(b.chunks(16)).enumerate() {
                if xs == ys {
                    continue;
                }
                for (i, (&x, &y)) in xs.iter().zip(ys).enumerate() {
                    let at = range.start + block * 16 + i;
                    if x != y && self.tracked(at) {
                        changes.push((at as u16, y));
                    }
                }
            }
        }
        changes
    }

    pub(super) fn graph(
        &self,
        trials: &[Trial],
        fields: &BTreeSet<usize>,
        vm: &Vm,
    ) -> Result<Value> {
        let step = progress("project", trials.len());
        let project = |state: &State| fields.iter().map(|&x| state.memory[x]).collect::<Vec<u8>>();
        let original = self.states.iter().map(project).collect::<Vec<_>>();
        let mut columns = vec![None; self.states[0].memory.len()];
        for (col, &offset) in fields.iter().enumerate() {
            columns[offset] = Some(col);
        }
        let mut nodes = BTreeMap::new();
        let mut edges = BTreeMap::<_, [usize; 3]>::new();
        let mut first = BTreeMap::new();
        let ids = self
            .commands
            .iter()
            .enumerate()
            .map(|(i, cmd)| *first.entry(cmd).or_insert(i + 1))
            .collect::<Vec<_>>();
        let mut paths_by_trial = Vec::new();
        let mut intern = |values: &Vec<u8>| {
            if let Some(&id) = nodes.get(values) {
                return id;
            }
            let id = nodes.len() + 2;
            nodes.insert(values.clone(), id);
            id
        };
        let prefix = original.iter().map(&mut intern).collect::<Vec<_>>();
        let mut record = |mut path: Vec<usize>, swap: Swap, result: Verdict| {
            let outcome = result as usize;
            if result != Verdict::Unfinished {
                path.push(outcome);
            }
            for (i, link) in path.windows(2).enumerate() {
                edges
                    .entry((link[0], ids[swap.index(i)], link[1]))
                    .or_default()[outcome] += 1;
            }
            paths_by_trial.push(path);
        };
        record(prefix.clone(), Swap(0, 0), Verdict::Win);
        for trial in trials {
            let mut path = prefix[..=trial.swap.0].to_vec();
            let mut values = original[trial.swap.0].clone();
            for changes in &trial.changes {
                for &(offset, value) in changes {
                    if let Some(col) = columns[usize::from(offset)] {
                        values[col] = value;
                    }
                }
                path.push(intern(&values));
            }
            record(path, trial.swap, trial.result);
            step();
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
            json!({"fields":describe(vm,&self.states[0].memory,fields)?,"nodes":values,"edges":edges,"paths":paths_by_trial}),
        )
    }
}

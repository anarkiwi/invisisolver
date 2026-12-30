//! Assign mandatory causal ancestors to the expeditions that need them.
use super::super::compare::mandatory;
use super::*;

type Edges = BTreeMap<String, BTreeSet<String>>;

fn order(mut deps: Edges, preferences: &Edges, ties: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(deps.len());
    while !deps.is_empty() {
        let (next, _) = deps
            .iter()
            .filter(|(_, needs)| needs.is_empty())
            .min_by_key(|(name, _)| {
                let conflicts = preferences
                    .get(*name)
                    .into_iter()
                    .flatten()
                    .filter(|p| deps.contains_key(*p))
                    .count();
                (
                    conflicts,
                    ties.iter().position(|s| s == *name).unwrap_or(usize::MAX),
                )
            })
            .with_context(|| format!("cyclic or missing requirement {deps:?}"))?;
        let next = next.clone();
        deps.remove(&next);
        for needs in deps.values_mut() {
            needs.remove(&next);
        }
        out.push(next);
    }
    Ok(out)
}

impl Planner<'_> {
    pub(super) fn plan(&self) -> Result<Vec<(String, Vec<String>)>> {
        let trips = &self.model.trips;
        let model = self.monitor.model;
        let mut owner = BTreeMap::new();
        let mut deps = Edges::new();
        let mut prefer = Edges::new();
        for (name, trip) in trips {
            let mut after = trip.after.iter().cloned().collect::<BTreeSet<_>>();
            if trip.finish {
                after.extend(trips.keys().filter(|n| *n != name).cloned());
            }
            deps.insert(name.clone(), after);
            for key in &trip.goals {
                ensure!(
                    owner.insert(key.clone(), name).is_none(),
                    "multiple expeditions for {key}"
                );
            }
        }
        let mut local = BTreeMap::<String, Edges>::new();
        let mut soft = Edges::new();
        for &i in self.monitor.order.iter().rev() {
            let step = &model.milestones[i];
            let Some(&trip) = owner.get(&step.id) else {
                continue;
            };
            let Some(gate) = &step.after else { continue };
            for need in mandatory(gate, &BTreeMap::new()) {
                let source = *owner.entry(need.to_string()).or_insert(trip);
                if source == trip {
                    local
                        .entry(trip.clone())
                        .or_default()
                        .entry(step.id.clone())
                        .or_default()
                        .insert(need.into());
                } else {
                    deps.get_mut(trip).unwrap().insert(source.clone());
                }
            }
        }
        for key in mandatory(&model.require, &BTreeMap::new()) {
            ensure!(owner.contains_key(key), "unassigned required goal {key}");
        }
        for (key, &trip) in &owner {
            let jobs = local.entry(trip.clone()).or_default();
            jobs.entry(key.clone()).or_default();
            if key == "win" {
                jobs.get_mut(key).unwrap().extend(
                    owner
                        .iter()
                        .filter(|(id, t)| *id != key && **t == trip)
                        .map(|(id, _)| id.clone()),
                );
            }
            for req in &self.nodes[key].method.needs {
                if self.nodes[req].milestone
                    && let Some(&supplier) = owner.get(req)
                {
                    if supplier == trip {
                        jobs.get_mut(key).unwrap().insert(req.clone());
                    } else {
                        deps.get_mut(trip).unwrap().insert(supplier.clone());
                    }
                }
            }
        }
        for step in &model.milestones {
            let Some(&trip) = owner.get(&step.id) else {
                continue;
            };
            for prior in step.strategy_after.iter().flatten() {
                if let Some(&supplier) = owner.get(prior) {
                    if trip == supplier {
                        soft.entry(step.id.clone())
                            .or_default()
                            .insert(prior.clone());
                    } else {
                        prefer
                            .entry(trip.clone())
                            .or_default()
                            .insert(supplier.clone());
                    }
                }
            }
        }
        order(deps, &prefer, &[])?
            .into_iter()
            .map(|trip| {
                let edges = local.remove(&trip).context("empty expedition")?;
                let mut ties = vec![];
                let mut seen = BTreeSet::new();
                for key in &trips[&trip].goals {
                    let mut stack = vec![key];
                    while let Some(id) = stack.pop() {
                        if seen.insert(id) {
                            ties.push(id.clone());
                            stack.extend(&edges[id]);
                        }
                    }
                }
                let jobs = order(edges, &soft, &ties)?;
                Ok((trip, jobs))
            })
            .collect()
    }
}

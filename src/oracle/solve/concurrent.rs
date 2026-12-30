//! Issue one ready order per turn while previously dispatched actors travel.
use super::*;

impl Planner<'_> {
    pub(super) fn concurrent(&mut self, goals: &[String]) -> Result<()> {
        let mut deps = BTreeMap::new();
        let mut pending = goals.to_vec();
        while let Some(key) = pending.pop() {
            if deps.contains_key(&key) {
                continue;
            }
            let mut needs = self.nodes[&key].method.needs.clone();
            if let Some(gate) = self
                .monitor
                .model
                .milestones
                .iter()
                .find(|s| s.id == key)
                .and_then(|s| s.after.as_ref())
            {
                needs.extend(
                    compare::mandatory(gate, &BTreeMap::new())
                        .into_iter()
                        .filter(|&n| !self.met(n))
                        .map(str::to_owned),
                );
            }
            pending.extend(needs.iter().cloned());
            deps.insert(key, needs);
        }
        let rank = rank(&deps)?;
        let mut flying = BTreeSet::new();
        let mut done = BTreeSet::new();
        while done.len() < deps.len() {
            let mut ready = vec![];
            let start = done.len();
            for (key, needs) in &deps {
                if done.contains(key) || !needs.iter().all(|k| done.contains(k)) {
                    continue;
                }
                if self.met(key) {
                    flying.remove(key);
                    done.insert(key.clone());
                } else if !flying.contains(key) {
                    ready.push(key);
                }
            }
            if start != done.len() {
                continue;
            }
            if let Some(key) = ready.into_iter().max_by_key(|k| rank[*k]) {
                let m = &self.nodes[key].method;
                let words = self.choices(m)?.context("expected actor order")?;
                let actor = matches!(m.mode, Mode::Dispatch)
                    .then(|| self.resolve(m.actor.as_ref().context("missing actor")?))
                    .transpose()?;
                let moving = actor.map(|id| (id, self.holder(id)));
                if self.trace {
                    eprintln!("dispatch {key}");
                }
                self.attempt(words, |p| {
                    p.met(key) || moving.is_some_and(|(id, from)| p.holder(id) != from)
                })
                .with_context(|| key.clone())?;
                if !self.met(key) {
                    flying.insert(key.clone());
                }
            } else {
                ensure!(!flying.is_empty(), "deadlocked orders");
                let turn = goal::global(self.vm.memory(), 2);
                self.act(self.model.actions.observe, &[], |p| {
                    goal::global(p.vm.memory(), 2) != turn
                })?;
            }
        }
        Ok(())
    }
}

// Count distinct dependent jobs, including joins, once per prerequisite.
fn rank(deps: &BTreeMap<String, Vec<String>>) -> Result<BTreeMap<String, usize>> {
    let mut counts = BTreeMap::new();
    for key in deps.keys() {
        let mut stack = vec![key];
        let mut seen = BTreeSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            *counts.entry(id.clone()).or_default() += 1;
            for need in &deps[id] {
                ensure!(need != key, "cyclic orders at {key}");
                stack.push(need);
            }
        }
    }
    Ok(counts)
}

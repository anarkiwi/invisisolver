//! Regress expedition objectives and verify refinements on snapshots.
use super::*;

fn leaves(p: &Predicate) -> Vec<Leaf> {
    let mut out = vec![];
    scaffold::targets(p, false, &mut out);
    out
}

impl Planner<'_> {
    pub(super) fn execute(&mut self, plan: &[(String, Vec<String>)]) -> Result<()> {
        for (i, (name, goals)) in plan.iter().enumerate() {
            let trip = &self.model.trips[name];
            eprintln!(
                "expedition {}/{} {name}, {} milestones, {} inputs, {}/{} probes, {:.1} probes/s",
                i + 1,
                plan.len(),
                self.history.progress(),
                self.inputs.len(),
                self.budget - self.probes,
                self.budget,
                (self.budget - self.probes) as f64 / self.started.elapsed().as_secs_f64()
            );
            loop {
                let start = self.checkpoint();
                let result = self.trip(trip, goals);
                if result.is_ok() {
                    break;
                }
                if !trip.stochastic || self.probes == 0 || self.inputs.len() >= self.depth {
                    return result.with_context(|| name.clone());
                }
                if self.trace {
                    eprintln!("repair {name} {result:?}")
                }
                self.restore(&start);
                if let Some(line) = &self.model.diversion {
                    self.attempt(vec![line.clone()], |p| p.turn.random)?;
                } else {
                    self.act(self.model.actions.diversion, &[], |p| p.turn.random)?;
                }
            }
        }
        Ok(())
    }
    fn trip(&mut self, t: &Trip, goals: &[String]) -> Result<()> {
        if t.concurrent {
            return self.concurrent(goals);
        }
        for key in goals {
            self.establish(key, &mut BTreeSet::new())?;
        }
        if !t.finish && !t.stay {
            self.walk(self.home)?;
            let mut keep = self.equipment.clone();
            for (name, node) in &self.nodes {
                if node.milestone
                    && !self.met(name)
                    && let Some(tool) = &node.method.weapon
                {
                    keep.insert(self.resolve(tool)?);
                }
                if !self.met(name)
                    && let Some((_, args)) = &node.method.binding
                {
                    for arg in args {
                        if !arg.starts_with("global:") {
                            keep.insert(self.resolve(arg)?);
                        }
                    }
                }
            }
            self.unload(&keep)?;
            for key in &self.model.maintain {
                self.establish(key, &mut BTreeSet::new())?;
            }
        }
        Ok(())
    }

    fn establish(&mut self, key: &str, active: &mut BTreeSet<String>) -> Result<()> {
        if self.met(key) {
            return Ok(());
        }
        ensure!(active.insert(key.to_owned()), "cyclic requirements {key}");
        let m = self.nodes[key].method.clone();
        if self.trace {
            eprintln!("need {key}")
        }
        for req in &m.needs {
            self.establish(req, active)
                .with_context(|| format!("{key} requires {req}"))?;
        }
        active.remove(key);
        if let Some(site) = &m.at {
            self.walk(self.resolve(site)?)?;
        }
        if let Some(name) = &m.follow {
            let actor = self.resolve(name)?;
            while self.holder(actor) != self.room() {
                let n = self.inputs.len();
                self.access(actor)?;
                ensure!(self.inputs.len() > n, "actor not directly reachable");
            }
        }
        if m.unload {
            self.unload(&BTreeSet::new())?;
        }
        if self.met(key) {
            return Ok(());
        }
        self.produce(key, &m)
            .with_context(|| format!("establish {key}"))?;
        ensure!(self.met(key), "unmet {key}");
        Ok(())
    }
    pub(super) fn choices(&self, m: &Method) -> Result<Option<Vec<String>>> {
        let mut words = if let Some(line) = &m.intent {
            vec![line.clone()]
        } else if let Some((slot, table)) = &m.match_global {
            let i = goal::global(self.vm.memory(), *slot) as usize;
            vec![table.get(i).context("no matching alternative")?.clone()]
        } else if let Some((action, params)) = &m.binding {
            let args = params
                .iter()
                .map(|s| {
                    if let Some(n) = s.strip_prefix("global:") {
                        let slot = n.parse()?;
                        ensure!(slot < 240, "invalid global");
                        Ok(goal::global(self.vm.memory(), slot) as u16)
                    } else {
                        self.resolve(s)
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            self.grammar.commands(*action, &args)
        } else {
            return Ok(None);
        };
        if let Some(actor) = &m.actor {
            let actor = self.vm.name(self.resolve(actor)?).to_lowercase();
            for word in &mut words {
                *word = format!("{actor}, {word}");
            }
        }
        Ok(Some(words))
    }
    fn produce(&mut self, key: &str, m: &Method) -> Result<()> {
        let target = &self.nodes[key].target;
        let roots = leaves(target);
        let a = &self.model.actions;
        if matches!(m.mode, Mode::Terminal) && m.intent.is_none() {
            let mut pcs = BTreeSet::new();
            target.addresses(&mut pcs);
            let words = pcs
                .into_iter()
                .flat_map(|pc| terminal::commands(self.ir, &self.grammar, self.room(), pc))
                .collect();
            return self.attempt(words, |p| p.met(key));
        }
        if matches!(m.mode, Mode::Drift | Mode::Wait) {
            let action = if matches!(m.mode, Mode::Wait) {
                a.wait
            } else {
                a.observe
            };
            while !self.met(key) {
                let old = goal::global(self.vm.memory(), 2);
                let prompt = self.vm.pc();
                if let Some(answer) = self.model.questions.get(&format!("{prompt:x}")) {
                    self.step(answer)?;
                } else if let Some(line) = &m.intent {
                    self.step(line)?;
                } else {
                    self.act(action, &[], |p| {
                        goal::global(p.vm.memory(), 2) != old || p.vm.pc() != prompt || p.met(key)
                    })?;
                }
            }
            if !self.holds(&self.monitor.win)
                && let Some(answer) = self.model.questions.get(&format!("{:x}", self.vm.pc()))
            {
                self.step(answer)?;
            }
            return Ok(());
        }
        if m.intent.is_none()
            && m.match_global.is_none()
            && m.binding.is_none()
            && matches!(m.mode, Mode::Once)
        {
            if let [Leaf::Parent(item, dest)] = roots[..]
                && dest != 0
                && self.holder(item) != 0
            {
                if dest == self.player {
                    return self.pickup(item);
                }
                return self.put(item, dest);
            }
            if let [Leaf::Flag(item, bit, on)] = roots[..]
                && (bit == a.open_bit || bit == a.lit_bit)
            {
                if m.at.is_none() {
                    self.access(item)?;
                }
                return self.set(item, bit, on);
            }
        }
        let via = if let Some(s) = &m.via {
            let Test::Leaf(f, _) = Test::atom(s, self.vm.game.story(), &self.vm)? else {
                unreachable!()
            };
            Some(f)
        } else {
            None
        };
        let progress = |p: &Self| m.advance.map(|slot| goal::global(p.vm.memory(), slot));
        loop {
            if let Some(w) = &m.weapon {
                self.pickup(self.resolve(w)?)?;
            }
            let words = if let Some(choices) = self.choices(m)? {
                choices
            } else {
                self.index
                    .refinements(
                        &self.vm,
                        &roots,
                        self.depth - self.inputs.len(),
                        via.as_ref(),
                    )
                    .into_iter()
                    .map(|i| self.index.commands[i].clone())
                    .filter(|s| !self.vm.game.directions.contains(s))
                    .collect()
            };
            let old = progress(self);
            self.attempt(words, |p| {
                p.met(key)
                    || p.model.questions.contains_key(&format!("{:x}", p.vm.pc()))
                    || match m.mode {
                        Mode::Combat => p.turn.random,
                        Mode::Repeat => progress(p) != old,
                        _ => false,
                    }
            })?;
            while !self.met(key)
                && !self.holds(&self.monitor.win)
                && let Some(answer) = self.model.questions.get(&format!("{:x}", self.vm.pc()))
            {
                self.step(answer)?;
            }
            if self.met(key) {
                return Ok(());
            }
            ensure!(
                matches!(m.mode, Mode::Combat | Mode::Repeat),
                "response did not establish {key}"
            );
        }
    }
}

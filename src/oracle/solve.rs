//! Partial-order expeditions grounded against the live VM.
mod concurrent;
mod gates;
mod grammar;
mod navigation;
mod network;
mod resources;
mod schedule;
mod terminal;
#[cfg(test)]
mod tests;
use super::*;
use crate::{
    goal::{self, Leaf, Test},
    objects,
    plan::Index,
    vm::{State, Turn},
};
use grammar::Grammar;
use navigation::Map;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Domain {
    player: String,
    home: String,
    equipment: Vec<String>,
    #[serde(default)]
    maintain: Vec<String>,
    #[serde(default)]
    questions: BTreeMap<String, String>,
    #[serde(default)]
    diversion: Option<String>,
    #[serde(default)]
    avoid: Vec<String>,
    location_global: Option<u8>,
    actions: Actions,
    light: Option<Light>,
    trips: BTreeMap<String, Trip>,
    methods: BTreeMap<String, Method>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Actions {
    take: u16,
    put: u16,
    drop: u16,
    open: u16,
    close: u16,
    open_bit: u8,
    light: u16,
    douse: u16,
    lit_bit: u8,
    wait: u16,
    observe: u16,
    diversion: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Light {
    lamp: String,
    alternative: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trip {
    goals: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    #[serde(default)]
    stochastic: bool,
    #[serde(default)]
    finish: bool,
    #[serde(default)]
    stay: bool,
    #[serde(default)]
    concurrent: bool,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Method {
    needs: Vec<String>,
    at: Option<String>,
    intent: Option<String>,
    match_global: Option<(u8, Vec<String>)>,
    actor: Option<String>,
    follow: Option<String>,
    reach: Option<Expr>,
    via: Option<String>,
    binding: Option<(u16, Vec<String>)>,
    mode: Mode,
    weapon: Option<String>,
    advance: Option<u8>,
    unload: bool,
}
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Once,
    Combat,
    Wait,
    Drift,
    Repeat,
    Terminal,
    Dispatch,
}
struct Node {
    target: Predicate,
    milestone: bool,
    method: Method,
}
struct Planner<'a> {
    model: &'a Domain,
    ir: &'a Value,
    grammar: Grammar,
    map: Map,
    index: Index,
    monitor: Monitor<'a>,
    history: History<'a>,
    vm: Vm,
    turn: Turn,
    player: u16,
    home: u16,
    equipment: BTreeSet<u16>,
    lights: Option<(u16, u16)>,
    conserve: BTreeMap<u16, u16>,
    nodes: BTreeMap<String, Node>,
    inputs: Vec<String>,
    probes: usize,
    budget: usize,
    depth: usize,
    trace: bool,
    deltas: bool,
    started: Instant,
}
struct Checkpoint<'a> {
    state: State,
    history: History<'a>,
    len: usize,
    turn: Turn,
}
fn view<'a>(vm: &'a Vm, turn: &'a Turn) -> View<'a> {
    View {
        vm,
        text: &turn.text,
        visited: &turn.visited,
        ended: turn.ended,
    }
}
impl<'a> Planner<'a> {
    fn checkpoint(&mut self) -> Checkpoint<'a> {
        Checkpoint {
            state: self.vm.state(),
            history: self.history.clone(),
            len: self.inputs.len(),
            turn: self.turn.clone(),
        }
    }
    fn restore(&mut self, point: &Checkpoint<'a>) {
        self.vm.restore(&point.state);
        self.history = point.history.clone();
        self.inputs.truncate(point.len);
        self.turn = point.turn.clone();
    }
    fn holds(&self, p: &Predicate) -> bool {
        p.holds(&view(&self.vm, &self.turn))
    }
    fn met(&self, name: &str) -> bool {
        let n = &self.nodes[name];
        if n.milestone {
            self.history.current(name)
        } else {
            self.holds(&n.target)
        }
    }
    fn resolve(&self, name: &str) -> Result<u16> {
        objects::resolve(name, &self.vm)
    }
    fn room(&self) -> u16 {
        goal::global(self.vm.memory(), 0) as u16
    }
    fn holder(&self, item: u16) -> u16 {
        objects::parent(self.vm.memory(), item)
    }
    fn has(&self, item: u16) -> bool {
        self.holder(item) == self.player
    }
    fn flag(&self, item: u16, bit: u8) -> bool {
        objects::flag(self.vm.memory(), item, bit)
    }
    fn delta(&self, line: &str, old: &[u8]) {
        let mem = self.vm.memory();
        let globals = (0..240)
            .filter_map(|i| {
                let n = goal::global(mem, i);
                (goal::global(old, i) != n).then_some((i, n))
            })
            .collect::<BTreeMap<_, _>>();
        let moves = (1..=self.vm.game.objects())
            .filter_map(|i| {
                let n = self.holder(i);
                (objects::parent(old, i) != n).then_some((i, n))
            })
            .collect::<BTreeMap<_, _>>();
        let flags = (1..=self.vm.game.objects())
            .flat_map(|i| objects::flipped(old, mem, i).map(move |f| (i, f)))
            .collect::<Vec<_>>();
        eprintln!(
            "{}",
            json!({"line":line,"pc":format!("{:x}",self.vm.pc()),"globals":globals,"moves":moves,"flags":flags,"text":self.turn.text})
        );
    }
    fn step(&mut self, line: &str) -> Result<()> {
        ensure!(self.probes > 0, "probe budget");
        ensure!(self.inputs.len() < self.depth, "depth");
        self.probes -= 1;
        let before = if self.deltas {
            self.vm.memory().to_vec()
        } else {
            vec![]
        };
        self.vm.line(line)?;
        self.turn = self.vm.run(&self.monitor.watch)?;
        self.inputs.push(line.to_string());
        if self.deltas {
            self.delta(line, &before);
        }
        if self.trace {
            eprintln!(
                "{} {:?} {} => {}",
                self.inputs.len(),
                self.vm.name(self.room()),
                line,
                self.turn
                    .text
                    .lines()
                    .find(|line| !line.is_empty())
                    .unwrap_or("")
            );
        }
        let v = view(&self.vm, &self.turn);
        self.monitor
            .observe(&mut self.history, &v, self.inputs.len(), None);
        ensure!(
            !goal::death_banner(v.text) && self.history.failure.is_none(),
            "unsafe {line}: {:?}",
            self.history.failure
        );
        ensure!(
            !self.vm.asks_key() && (!v.ended || self.monitor.win.holds(&v)),
            "unexpected stop at {line}"
        );
        Ok(())
    }
    fn walk(&mut self, to: u16) -> Result<()> {
        if self.room() == to {
            return Ok(());
        }
        let saved = self.checkpoint();
        if self.direct(to).is_err() {
            self.restore(&saved);
            self.portal(to)
        } else {
            Ok(())
        }
    }
    fn direct(&mut self, to: u16) -> Result<()> {
        if self.room() == to {
            return Ok(());
        }
        let never = &self.monitor.never;
        let path = self
            .map
            .route(
                &mut self.vm,
                to,
                self.depth - self.inputs.len(),
                &mut self.probes,
                &self.monitor.watch,
                |vm, t| {
                    !goal::death_banner(&t.text)
                        && never.as_ref().is_none_or(|p| !p.holds(&view(vm, t)))
                },
            )?
            .with_context(|| {
                format!(
                    "no route from {} to {}",
                    self.vm.name(self.room()),
                    self.vm.name(to)
                )
            })?;
        for word in path {
            self.step(&word)?;
        }
        ensure!(self.room() == to, "route diverged");
        Ok(())
    }
    fn attempt(&mut self, words: Vec<String>, ok: impl Fn(&Self) -> bool) -> Result<()> {
        let before = self.checkpoint();
        for word in &words {
            if self.step(word).is_ok() && ok(self) {
                return Ok(());
            }
            self.restore(&before);
            if self.probes == 0 {
                break;
            }
        }
        bail!(
            "no verified effect from {:?} in {}",
            words.first(),
            self.vm.name(self.room())
        )
    }
    fn act(&mut self, id: u16, args: &[u16], ok: impl Fn(&Self) -> bool) -> Result<()> {
        self.attempt(self.grammar.commands(id, args), ok)
    }
    fn set(&mut self, item: u16, bit: u8, on: bool) -> Result<()> {
        if self.flag(item, bit) == on {
            return Ok(());
        }
        let a = &self.model.actions;
        let id = match (bit, on) {
            (b, true) if b == a.open_bit => a.open,
            (b, false) if b == a.open_bit => a.close,
            (b, true) if b == a.lit_bit => a.light,
            (b, false) if b == a.lit_bit => a.douse,
            _ => bail!("no flag operation"),
        };
        self.act(id, &[item], |p| p.flag(item, bit) == on)
    }
    fn illuminate(&mut self, exclude: Option<u16>) -> Result<()> {
        if let Some((lamp, other)) = self.lights
            && self.has(lamp)
            && exclude != Some(lamp)
        {
            self.set(
                lamp,
                self.model.actions.lit_bit,
                !self.has(other) || exclude == Some(other),
            )?;
        }
        Ok(())
    }
    fn access(&mut self, item: u16) -> Result<()> {
        if self.has(item) {
            return Ok(());
        }
        let room = objects::room(self.vm.memory(), item);
        ensure!(room != 0, "unplaced {}", self.vm.name(item));
        self.walk(room)
    }
    fn pickup(&mut self, item: u16) -> Result<()> {
        if self.has(item) {
            return Ok(());
        }
        self.access(item)?;
        let parent = self.holder(item);
        let a = &self.model.actions;
        let take = |p: &mut Self| p.act(p.model.actions.take, &[item], |q| q.has(item));
        if parent != self.room() && parent != 0 && !self.flag(parent, a.open_bit) {
            let saved = self.checkpoint();
            if self.set(parent, a.open_bit, true).is_err() {
                self.restore(&saved);
            }
        }
        take(self).with_context(|| format!("acquire {}", self.vm.name(item)))?;
        if let Some(&callback) = self.conserve.get(&item)
            && let Some(ticks) = self.index.countdown(&self.vm, callback)
        {
            if self.trace {
                eprintln!(
                    "conserve {} callback {callback} in {ticks} ticks",
                    self.vm.name(item)
                );
            }
            self.set(item, self.model.actions.lit_bit, false)?;
            ensure!(
                self.index.countdown(&self.vm, callback).is_none(),
                "resource still expiring"
            );
        }
        if self.lights.is_some_and(|(a, b)| a == item || b == item) {
            self.illuminate(None)?;
        }
        Ok(())
    }
    fn put(&mut self, item: u16, dest: u16) -> Result<()> {
        if self.holder(item) == dest {
            return Ok(());
        }
        self.pickup(item)?;
        self.access(dest)?;
        self.set(dest, self.model.actions.open_bit, true)?;
        self.illuminate(Some(item))?;
        self.act(self.model.actions.put, &[item, dest], |p| {
            p.holder(item) == dest
        })
    }
    fn unload(&mut self, keep: &BTreeSet<u16>) -> Result<()> {
        for item in 1..=self.vm.game.objects() {
            if self.has(item) && !keep.contains(&item) {
                self.act(self.model.actions.drop, &[item], |p| !p.has(item))?;
            }
        }
        Ok(())
    }
}

pub(crate) fn solve(
    story: &[u8],
    ir_text: &str,
    oracle: &str,
    domain: &str,
    depth: usize,
    seed: u32,
    budget: usize,
) -> Result<Value> {
    let model: Model = serde_json::from_str(oracle)?;
    let domain: Domain = serde_json::from_str(domain)?;
    let ir: Value = serde_json::from_str(ir_text)?;
    ensure!(ir.get("schema").is_some(), "expected ZIL IR");
    let mut vm = goal::boot(story, seed)?;
    let (mut monitor, mut history) = Monitor::new(&model, &vm)?;
    let turn = vm.run(&monitor.watch)?;
    monitor.observe(&mut history, &view(&vm, &turn), 0, None);
    ensure!(
        domain.actions.open_bit < objects::attributes(vm.memory())
            && domain.actions.lit_bit < objects::attributes(vm.memory()),
        "invalid attributes"
    );
    let mut nodes = BTreeMap::new();
    let mut facts = BTreeSet::new();
    let mut keys: BTreeSet<_> = domain
        .trips
        .values()
        .flat_map(|t| t.goals.iter())
        .chain(domain.methods.keys())
        .chain(domain.methods.values().flat_map(|m| &m.needs))
        .cloned()
        .collect();
    keys.extend(domain.maintain.iter().cloned());
    keys.extend(model.milestones.iter().map(|s| s.id.clone()));
    for name in keys {
        let method = domain.methods.get(&name).cloned().unwrap_or_default();
        let id = model.milestones.iter().position(|s| s.id == name);
        let target = if let Some(i) = id {
            monitor.tests[i].clone()
        } else if name == "win" {
            monitor.win.clone()
        } else {
            Predicate::parse(
                method.reach.as_ref().unwrap_or(&Expr::Atom(name.clone())),
                story,
                &vm,
            )
            .with_context(|| name.clone())?
        };
        ensure!(
            [
                method.intent.is_some(),
                method.match_global.is_some(),
                method.binding.is_some()
            ]
            .into_iter()
            .filter(|x| *x)
            .count()
                <= 1,
            "ambiguous method for {name}"
        );
        for line in method
            .intent
            .iter()
            .chain(method.match_global.iter().flat_map(|(_, choices)| choices))
        {
            ensure!(
                !line.trim().is_empty() && !line.contains(['\n', '\r', ';', '.']),
                "expected a single intent"
            );
        }
        ensure!(
            method.advance.is_none_or(|n| n < 240)
                && method.match_global.as_ref().is_none_or(|(n, _)| *n < 240),
            "invalid global in {name}"
        );
        target.addresses(&mut monitor.watch);
        if method.intent.is_none()
            && method.match_global.is_none()
            && method.binding.is_none()
            && matches!(method.mode, Mode::Once | Mode::Repeat | Mode::Combat)
        {
            let mut terms = vec![];
            scaffold::targets(&target, false, &mut terms);
            facts.extend(terms);
        }
        nodes.insert(
            name,
            Node {
                target,
                milestone: id.is_some(),
                method,
            },
        );
    }
    let index = Index::ground_ir(
        &ir,
        &mut Vm::new(&vm.game, seed),
        &goal::Spec::grounding(seed, &facts, None),
    )?;
    let id = |s: &String| objects::resolve(s, &vm);
    let mut p = Planner {
        model: &domain,
        ir: &ir,
        grammar: Grammar::new(&ir, &vm),
        map: Map::new(&ir, &vm, &domain.avoid, domain.location_global)?,
        player: id(&domain.player)?,
        home: id(&domain.home)?,
        equipment: domain.equipment.iter().map(id).collect::<Result<_>>()?,
        conserve: resources::consumables(&ir, domain.actions.lit_bit, domain.actions.douse),
        lights: domain
            .light
            .as_ref()
            .map(|l| -> Result<_> { Ok((id(&l.lamp)?, id(&l.alternative)?)) })
            .transpose()?,
        inputs: vec![],
        probes: budget,
        budget,
        depth,
        index,
        monitor,
        history,
        vm,
        turn,
        nodes,
        deltas: std::env::var_os("INVISISOLVER_DELTAS").is_some(),
        trace: std::env::var_os("INVISISOLVER_TRACE").is_some(),
        started: Instant::now(),
    };
    let plan = p.plan()?;
    let error = p.execute(&plan).err().map(|e| format!("{e:#}"));
    if let Some(err) = &error {
        eprintln!("plan failed: {err}")
    }
    let verdict = judge(
        story,
        &model,
        Run {
            seed,
            inputs: p.inputs.iter().cloned().map(Action::Line).collect(),
        },
    )?;
    Ok(json!({
        "passed": error.is_none() && verdict["passed"]==true,
        "seed":seed,
        "inputs":p.inputs,
        "verdict":verdict,
        "expeditions":plan.iter().map(|(name,_)|name).collect::<Vec<_>>(),
        "objectives":plan.iter().map(|(name,jobs)|(name,jobs)).collect::<BTreeMap<_,_>>(),
        "blocked":error,
        "executed":budget-p.probes
    }))
}

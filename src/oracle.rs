//! Independent evaluation of partial-order hand solutions on fresh VM runs.
mod budget;
mod compare;
mod machine;
mod predicate;
pub(crate) mod scaffold;
pub(crate) mod solve;
pub(crate) use compare::compare;

use crate::{
    goal::{Expr, View},
    script::Input,
    vm::{Game, Vm},
};
use anyhow::{Context, Result, bail, ensure};
use budget::{Budget, Clock};
use predicate::Predicate;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    time::Instant,
};

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Gate {
    Id(String),
    Earlier { earlier: String },
    All(Vec<Gate>),
    Any { any: Vec<Gate> },
}

impl Gate {
    fn references<'a>(&'a self, ids: &mut BTreeSet<&'a str>, allow_earlier: bool) -> Result<()> {
        match self {
            Self::Id(id) => {
                ids.insert(id);
            }
            Self::Earlier { earlier: id } => {
                ensure!(allow_earlier, "earlier needs version 2 milestone.after");
                ids.insert(id);
            }
            Self::All(parts) | Self::Any { any: parts } => {
                ensure!(!parts.is_empty(), "empty dependency group");
                for part in parts {
                    part.references(ids, allow_earlier)?;
                }
            }
        }
        Ok(())
    }

    fn met(&self, times: &BTreeMap<&str, usize>, before: usize) -> bool {
        self.satisfied(times, before, true)
    }

    fn matches(&self, test: &impl Fn(&str, bool) -> bool) -> bool {
        match self {
            Self::Id(id) => test(id, false),
            Self::Earlier { earlier } => test(earlier, true),
            Self::All(parts) => parts.iter().all(|p| p.matches(test)),
            Self::Any { any } => any.iter().any(|p| p.matches(test)),
        }
    }

    fn satisfied(&self, times: &BTreeMap<&str, usize>, at: usize, strict: bool) -> bool {
        self.matches(&|id, earlier| {
            times
                .get(id)
                .is_some_and(|&t| t < at || (!strict && !earlier && t == at))
        })
    }

    fn current(&self, h: &History) -> bool {
        self.matches(&|id, _| h.current(id))
    }
}

impl Milestone {
    fn eligible(&self, times: &BTreeMap<&str, usize>, at: usize) -> bool {
        self.after
            .as_ref()
            .is_none_or(|gate| gate.satisfied(times, at, self.strict))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Milestone {
    id: String,
    after: Option<Gate>,
    strategy_after: Option<Vec<String>>,
    #[serde(default)]
    strict: bool,
    #[serde(default)]
    rising: bool,
    live: Option<bool>,
    reach: Expr,
    before: Option<Expr>,
    execution: Option<machine::Spec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: String,
    when: Expr,
    ensure: Expr,
    within: Option<usize>,
    budget: Option<Budget>,
    #[serde(rename = "while")]
    keep: Option<Expr>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    version: u32,
    story_sha256: String,
    milestones: Vec<Milestone>,
    require: Gate,
    win: Expr,
    never: Option<Expr>,
    #[serde(default)]
    rules: Vec<Rule>,
}

impl Model {
    fn order(&self) -> Result<Vec<usize>> {
        ensure!(matches!(self.version, 1 | 2), "unsupported oracle version");
        let mut names = BTreeMap::new();
        for (i, m) in self.milestones.iter().enumerate() {
            ensure!(
                !m.id.trim().is_empty() && names.insert(m.id.as_str(), i).is_none(),
                "invalid or duplicate milestone {:?}",
                m.id
            );
            ensure!(
                m.execution.is_none() || self.version == 2,
                "execution needs version 2"
            );
            ensure!(
                m.before.is_none() || self.version == 2,
                "before needs version 2"
            );
            ensure!(
                m.live.is_none() || self.version == 2,
                "live needs version 2"
            );
            ensure!(!m.strict || m.after.is_some(), "strict needs prerequisites");
        }
        let mut ids = BTreeSet::new();
        self.require.references(&mut ids, false)?;
        for id in ids {
            ensure!(names.contains_key(id), "unknown required milestone {id}");
        }
        let mut rules = BTreeSet::new();
        for r in &self.rules {
            ensure!(
                r.within.is_some() || r.budget.is_some(),
                "rule {} needs within or budget",
                r.id
            );
            if let Some(b) = r.budget {
                ensure!(self.version == 2, "budget needs version 2");
                b.validate()?;
            }
            ensure!(
                !r.id.trim().is_empty()
                    && rules.insert(&r.id)
                    && !names.contains_key(r.id.as_str()),
                "invalid or duplicate rule {:?}",
                r.id
            );
        }
        let mut edges = vec![vec![]; names.len()];
        let mut counts = vec![0; names.len()];
        let mut ready = VecDeque::new();
        for (i, m) in self.milestones.iter().enumerate() {
            let mut deps = BTreeSet::new();
            if let Some(after) = &m.after {
                after.references(&mut deps, self.version == 2)?;
            }
            if let Some(strategy) = &m.strategy_after {
                ensure!(
                    self.version == 2 && !strategy.is_empty(),
                    "strategy_after needs version 2 and at least one ID"
                );
                for parent in strategy {
                    ensure!(
                        names.contains_key(parent.as_str())
                            && parent != &m.id
                            && deps.insert(parent.as_str()),
                        "invalid or duplicate strategy predecessor {parent} for {}",
                        m.id
                    );
                }
            }
            if !deps.is_empty() {
                for id in deps {
                    let &j = names
                        .get(id)
                        .with_context(|| format!("unknown prerequisite {id}"))?;
                    edges[j].push(i);
                    counts[i] += 1;
                }
            } else {
                ready.push_back(i);
            }
        }
        let mut order = vec![];
        while let Some(i) = ready.pop_front() {
            order.push(i);
            for &j in &edges[i] {
                counts[j] -= 1;
                if counts[j] == 0 {
                    ready.push_back(j);
                }
            }
        }
        ensure!(order.len() == names.len(), "cyclic milestone dependencies");
        Ok(order)
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Action {
    Line(String),
    Key { key: String },
    Tick { tick: bool },
}

impl Action {
    fn give(self, vm: &mut Vm) -> Result<()> {
        match self {
            Self::Line(s) => Input::Line(s),
            Self::Key { key } => Input::key(&key)?,
            Self::Tick { tick: true } => Input::Tick,
            Self::Tick { tick: false } => bail!("expected tick=true"),
        }
        .give(vm)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    seed: u32,
    inputs: Vec<Action>,
}

#[derive(Clone)]
struct Obligation<'a> {
    spec: &'a Rule,
    when: Predicate,
    ensure: Predicate,
    keep: Option<Predicate>,
    start: Option<usize>,
    clock: Option<Clock>,
    count: usize,
}

impl Obligation<'_> {
    fn check(&mut self, view: &View, turn: usize) -> Option<Value> {
        if self.start.is_none() && self.when.holds(view) {
            self.start = Some(turn);
            self.clock = self.spec.budget.map(|b| b.start(view));
        }
        let start = self.start?;
        if let Some(mut err) = self.clock.as_mut().and_then(|c| c.advance(view)) {
            err["rule"] = json!(self.spec.id);
            err["triggered"] = json!(start);
            err["at"] = json!(turn);
            return Some(err);
        }
        if self.ensure.holds(view) {
            self.clock = None;
            self.start = None;
            self.count += 1;
            return None;
        }
        let reason = if self.keep.as_ref().is_some_and(|p| !p.holds(view)) {
            "while"
        } else if self.spec.within.is_some_and(|k| turn - start >= k) {
            "deadline"
        } else {
            return None;
        };
        Some(json!({"rule":self.spec.id,"triggered":start,"at":turn,"reason":reason}))
    }
}

struct Monitor<'a> {
    model: &'a Model,
    order: Vec<usize>,
    watch: BTreeSet<usize>,
    win: Predicate,
    never: Option<Predicate>,
    tests: Vec<Predicate>,
    before: Vec<Option<Predicate>>,
    machines: BTreeMap<usize, machine::Machine<'a>>,
}

#[derive(Clone)]
struct History<'a> {
    achieved: BTreeSet<(usize, usize)>,
    cursors: BTreeMap<usize, Option<machine::Cursor>>,
    previous: Vec<bool>,
    prepared: Vec<bool>,
    unprepared: BTreeMap<&'a str, usize>,
    first: BTreeMap<&'a str, usize>,
    early: BTreeMap<&'a str, usize>,
    times: BTreeMap<&'a str, usize>,
    live_missing: BTreeSet<&'a str>,
    failure: Option<Value>,
    rules: Vec<Obligation<'a>>,
}

impl History<'_> {
    fn current(&self, id: &str) -> bool {
        self.times.contains_key(id) && !self.live_missing.contains(id)
    }

    fn progress(&self) -> usize {
        self.times.len() - self.live_missing.len()
    }
}

impl<'a> Monitor<'a> {
    fn new(model: &'a Model, vm: &Vm) -> Result<(Self, History<'a>)> {
        let game = &vm.game;
        let story = game.story();
        ensure!(
            model.story_sha256 == game.program.story().sha256(),
            "oracle story mismatch"
        );
        let order = model.order()?;

        let mut watch = BTreeSet::new();
        let mut compile = |expr: &Expr| -> Result<Predicate> {
            let test = Predicate::parse(expr, story, vm)?;
            test.addresses(&mut watch);
            Ok(test)
        };
        let win = compile(&model.win)?;
        let never = model.never.as_ref().map(&mut compile).transpose()?;
        let tests = model
            .milestones
            .iter()
            .map(|m| compile(&m.reach).with_context(|| format!("milestone {}", m.id)))
            .collect::<Result<Vec<_>>>()?;
        let before = model
            .milestones
            .iter()
            .map(|m| {
                m.before
                    .as_ref()
                    .map(&mut compile)
                    .transpose()
                    .with_context(|| format!("before {}", m.id))
            })
            .collect::<Result<Vec<_>>>()?;
        let rules = model
            .rules
            .iter()
            .map(|r| {
                Ok(Obligation {
                    spec: r,
                    when: compile(&r.when)?,
                    ensure: compile(&r.ensure)?,
                    keep: r.keep.as_ref().map(&mut compile).transpose()?,
                    start: None,
                    clock: None,
                    count: 0,
                })
            })
            .collect::<Result<Vec<_>>>()?;

        let mut machines = BTreeMap::new();
        for (i, m) in model.milestones.iter().enumerate() {
            if let Some(spec) = &m.execution {
                machines.insert(
                    i,
                    spec.compile(&mut compile)
                        .with_context(|| format!("execution for {}", m.id))?,
                );
            }
        }
        let history = History {
            achieved: BTreeSet::new(),
            cursors: machines.keys().map(|&i| (i, None)).collect(),
            previous: vec![false; tests.len()],
            prepared: before.iter().map(Option::is_none).collect(),
            unprepared: BTreeMap::new(),
            first: BTreeMap::new(),
            early: BTreeMap::new(),
            times: BTreeMap::new(),
            live_missing: BTreeSet::new(),
            failure: None,
            rules,
        };
        Ok((
            Self {
                model,
                order,
                watch,
                win,
                never,
                tests,
                before,
                machines,
            },
            history,
        ))
    }

    fn observe(
        &self,
        h: &mut History<'a>,
        view: &View,
        n: usize,
        mut log: Option<&mut machine::Log<'a>>,
    ) {
        let History {
            cursors,
            achieved,
            rules,
            previous,
            prepared,
            unprepared,
            times,
            live_missing,
            first,
            early,
            failure,
        } = h;
        let model = self.model;
        if failure.is_none() && self.never.as_ref().is_some_and(|p| p.holds(view)) {
            *failure = Some(json!({"at":n,"reason":"never"}));
        }
        for rule in rules {
            if let Some(error) = rule.check(view, n) {
                failure.get_or_insert(error);
            }
        }
        for &i in &self.order {
            let m = &model.milestones[i];
            if times.contains_key(m.id.as_str()) {
                if m.live == Some(true) {
                    if self.tests[i].holds(view) {
                        live_missing.remove(m.id.as_str());
                    } else {
                        live_missing.insert(m.id.as_str());
                    }
                }
                continue;
            }
            let was_prepared = prepared[i];
            prepared[i] = self.before[i].as_ref().is_none_or(|p| p.holds(view));
            let holds = self.tests[i].holds(view);
            let reached = holds && (!m.rising || !previous[i]);
            previous[i] = holds;
            if reached {
                let observed = first.entry(m.id.as_str()).or_insert(n);
                if model.version == 2 && !m.rising && *observed < n {
                    continue;
                }
                if !was_prepared {
                    unprepared.entry(m.id.as_str()).or_insert(n);
                }
                if was_prepared && m.eligible(times, n) {
                    times.insert(m.id.as_str(), n);
                    if m.live == Some(true) {
                        // The previous-prompt guard applies only to the first completion.
                        prepared[i] = true;
                    }
                } else {
                    early.entry(m.id.as_str()).or_insert(n);
                }
            }
        }
        for (&i, machine) in &self.machines {
            let step = &model.milestones[i];
            if let Some(Some(at)) = cursors.get_mut(&i)
                && let Some(mut error) = at.check_budget(view, n)
            {
                error["milestone"] = json!(step.id);
                failure.get_or_insert(error);
            }
            if let Some(Some(at)) = cursors.get(&i)
                && machine.states[at.state]
                    .target
                    .as_ref()
                    .is_some_and(|t| t.holds(view))
            {
                achieved.insert((i, at.state));
            }
            if times.contains_key(step.id.as_str())
                || !step.rising && early.contains_key(step.id.as_str())
            {
                cursors.remove(&i);
            } else if step.eligible(times, n)
                && let Some(error) = machine.advance(
                    &step.id,
                    cursors.get_mut(&i).unwrap(),
                    view,
                    n,
                    log.as_deref_mut(),
                )
            {
                failure.get_or_insert(error);
            }
        }
    }
}
fn judge(story: &[u8], model: &Model, run: Run) -> Result<Value> {
    let game = Game::new(story)?;

    let mut vm = Vm::new(&game, run.seed);
    let (monitor, mut history) = Monitor::new(model, &vm)?;
    let mut execution = machine::Log::new();
    let mut won = false;
    let mut death_banners = 0;
    let total = run.inputs.len();
    let started = Instant::now();
    for (n, action) in std::iter::once(None)
        .chain(run.inputs.into_iter().map(Some))
        .enumerate()
    {
        if let Some(action) = action {
            action.give(&mut vm).with_context(|| format!("input {n}"))?;
        }
        let turn = vm
            .run(&monitor.watch)
            .with_context(|| format!("turn {n}"))?;
        let view = View {
            vm: &vm,
            text: &turn.text,
            visited: &turn.visited,
            ended: turn.ended,
        };
        death_banners += usize::from(crate::goal::death_banner(&turn.text));
        monitor.observe(&mut history, &view, n, Some(&mut execution));
        if n == total {
            won = monitor.win.holds(&view);
        }
        if n > 0 && (n % 250 == 0 || n == total) {
            eprintln!(
                "oracle {n}/{total} {:.1} inputs/s",
                n as f64 / started.elapsed().as_secs_f64()
            );
        }
    }
    let required = model.require.current(&history);
    let History {
        rules,
        unprepared,
        prepared,
        times,
        live_missing,
        first,
        early,
        failure,
        ..
    } = history;
    let mut pending = BTreeMap::new();
    let mut responses = BTreeMap::new();
    for r in rules {
        responses.insert(&r.spec.id, r.count);
        if let Some(start) = r.start {
            pending.insert(&r.spec.id, start);
        }
    }
    let mut needs_preparation = vec![];
    let mut missed = vec![];
    let mut deviations = vec![];
    let mut ready = vec![];
    let mut blocked = vec![];
    for (i, m) in model.milestones.iter().enumerate() {
        if let Some(at) = first.get(m.id.as_str()) {
            for parent in m.strategy_after.iter().flatten() {
                if first.get(parent.as_str()).is_none_or(|t| t > at) {
                    deviations.push((parent, &m.id));
                }
            }
            if model.version == 2 && !m.rising && early.contains_key(m.id.as_str()) {
                missed.push(&m.id);
                continue;
            }
        }
        if times.contains_key(m.id.as_str()) && !live_missing.contains(m.id.as_str()) {
            continue;
        }
        if m.eligible(&times, total + 1) {
            ready.push(&m.id);
            if !prepared[i] {
                needs_preparation.push(&m.id);
            }
        } else {
            blocked.push(&m.id);
        }
    }
    let score = (game.version() == 3 && !crate::goal::timed(story))
        .then(|| crate::goal::global(vm.memory(), 1));
    Ok(json!({
        "score":score,"death_banners":death_banners,
        "passed":won && required && failure.is_none() && pending.is_empty(),
        "seed":run.seed,"inputs":total,"win":won,"required":required,"met_at":times,"live_missing":live_missing,
        "execution":execution,"first_at":first,"missed":missed,"strategy_deviations":deviations,
        "unprepared_at":unprepared,"needs_preparation":needs_preparation,
        "early_at":early,"ready":ready,"blocked":blocked,"violation":failure,"pending":pending,"responses":responses
    }))
}

pub(crate) fn run(story: &[u8], model: &str, run: &str) -> Result<()> {
    let model = serde_json::from_str(&fs::read_to_string(model)?)?;
    let inputs = if run == "-" {
        serde_json::from_reader(io::stdin().lock())?
    } else {
        serde_json::from_str(&fs::read_to_string(run)?)?
    };
    let verdict = judge(story, &model, inputs)?;
    println!("{verdict}");
    ensure!(verdict["passed"] == true, "oracle failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(story: &[u8], mut model: Value, inputs: Value) -> Result<Value> {
        if model["version"].is_null() {
            model["version"] = json!(1);
        }
        model["story_sha256"] = json!(Game::new(story)?.program.story().sha256());
        judge(
            story,
            &serde_json::from_value(model)?,
            serde_json::from_value(json!({"seed":1,"inputs":inputs}))?,
        )
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn prerequisites_and_transitions() -> Result<()> {
        let story = fs::read("target/timed.z3")?;
        let mut model = json!({"milestones":[
            {"id":"both","after":["blue","red"],"reach":"global:4=1"},
            {"id":"blue","reach":"global:4=1"},
            {"id":"red","reach":"global:3=1"},
            {"id":"other","reach":"global:5>1"}],
            "require":{"any":["other",["both","red"]]},"win":"global:3=1"});
        for route in [json!(["red", "blue"]), json!(["blue", "red"])] {
            let row = play(&story, model.clone(), route)?;
            assert_eq!(row["passed"], true);
            assert_eq!(row["met_at"]["both"], 2);
        }
        let partial = play(&story, model.clone(), json!(["red"]))?;
        assert_eq!(partial["win"], true);
        assert_eq!(partial["death_banners"], 0);
        assert_eq!(partial["score"], 0);
        assert_eq!(partial["passed"], false);
        assert_eq!(partial["blocked"], json!(["both"]));
        model["milestones"][0]["rising"] = json!(true);
        let early = play(&story, model.clone(), json!(["blue", "red", "wait"]))?;
        assert_eq!(early["early_at"]["both"], 1);
        assert_eq!(early["required"], false);
        model["milestones"][0]["rising"] = json!(false);
        model["milestones"][0]["strict"] = json!(true);
        assert_eq!(
            play(&story, model.clone(), json!(["blue", "red"]))?["passed"],
            false
        );
        assert_eq!(
            play(&story, model.clone(), json!(["blue", "red", "wait"]))?["passed"],
            true
        );
        model["never"] = json!("global:4=1");
        assert_eq!(
            play(&story, model, json!(["blue", "red", "wait"]))?["violation"]["at"],
            1
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn count_death_banners_even_if_play_continues() -> Result<()> {
        let story = fs::read("target/hazard.z3")?;
        let model = json!({"milestones":[{"id":"safe","reach":"global:3=2"}],
            "require":"safe","win":"global:3=2","never":"death"});
        let row = play(&story, model, json!(["risk", "risk", "rescue"]))?;
        assert_eq!(row["win"], true);
        assert_eq!(row["death_banners"], 2);
        assert_eq!(row["violation"]["at"], 1);
        assert_eq!(row["passed"], false);
        Ok(())
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn responses_do_not_renew_their_own_deadline() -> Result<()> {
        let story = fs::read("target/windows.z5")?;
        let mut model = json!({"milestones":[{"id":"start","reach":"status=Ticks 0"}],
            "require":"start","win":{"not":"key"},
            "rules":[{"id":"answer","when":"key","ensure":{"not":"key"},"within":2}]});
        let answer = json!({"key":"enter"});
        let tick = json!({"tick":true});
        let pass = play(
            &story,
            model.clone(),
            json!(["key", tick, answer, "key", answer]),
        )?;
        assert_eq!(pass["passed"], true);
        assert_eq!(pass["responses"]["answer"], 2);
        let fail = play(&story, model.clone(), json!(["key", tick, tick, answer]))?;
        assert_eq!(fail["violation"]["reason"], "deadline");
        assert_eq!(fail["violation"]["triggered"], 1);
        assert_eq!(fail["violation"]["at"], 3);
        assert_eq!(fail["passed"], false);
        let open = play(&story, model.clone(), json!(["key"]))?;
        assert_eq!(open["pending"]["answer"], 1);
        model["rules"][0]["while"] = json!("global:0=0");
        let broken = play(&story, model.clone(), json!(["key", tick, answer]))?;
        assert_eq!(broken["violation"]["reason"], "while");
        assert!(play(&story, model, json!([{"tick":false}])).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn first_occurrence_and_strategy_are_independent() -> Result<()> {
        let story = fs::read("target/timed.z3")?;
        let mut model = json!({"version":2,"milestones":[
            {"id":"blue","reach":"global:4=1","after":["red"]},
            {"id":"red","reach":"global:3=1"}],
            "require":["blue","red"],"win":"global:3=1"});
        let reversed = json!(["blue", "red", "wait"]);
        let missed = play(&story, model.clone(), reversed.clone())?;
        assert_eq!(missed["first_at"]["blue"], 1);
        assert_eq!(missed["missed"], json!(["blue"]));
        assert_eq!(missed["passed"], false);
        assert!(missed["met_at"]["blue"].is_null());
        assert_eq!(
            play(&story, model.clone(), json!(["red", "blue"]))?["passed"],
            true
        );
        model["require"] = json!({"any":["blue","red"]});
        assert_eq!(
            play(&story, model.clone(), reversed.clone())?["passed"],
            true
        );
        model["require"] = json!(["blue", "red"]);
        model["milestones"][0]
            .as_object_mut()
            .unwrap()
            .remove("after");
        model["milestones"][0]["strategy_after"] = json!(["red"]);
        let independent = play(&story, model.clone(), reversed)?;
        assert_eq!(independent["passed"], true);
        assert_eq!(independent["met_at"]["blue"], 1);
        assert_eq!(independent["strategy_deviations"], json!([["red", "blue"]]));
        assert_eq!(
            play(&story, model.clone(), json!(["red"]))?["passed"],
            false
        );
        for bad in [
            json!([]),
            json!(["blue"]),
            json!(["absent"]),
            json!(["red", "red"]),
        ] {
            model["milestones"][0]["strategy_after"] = bad;
            assert!(play(&story, model.clone(), json!([])).is_err());
        }
        Ok(())
    }

    #[test]
    fn mixed_boundaries_are_local_to_each_alternative() -> Result<()> {
        let mut step: Milestone = serde_json::from_value(json!({
            "id":"end","reach":"ended",
            "after":[{"earlier":"start"},{"any":[{"earlier":"key"},"bypass"]}]
        }))?;
        let mut times = BTreeMap::from([("start", 0), ("key", 1)]);
        assert!(!step.eligible(&times, 1));
        assert!(step.eligible(&times, 2));
        times.insert("bypass", 1);
        assert!(step.eligible(&times, 1));
        step.strict = true;
        assert!(!step.eligible(&times, 1));
        assert!(step.eligible(&times, 2));
        step.strict = false;
        times.insert("bypass", 0);
        assert!(!step.eligible(&times, 0));
        assert!(step.eligible(&times, 1));
        assert_eq!(
            compare::mandatory(step.after.as_ref().unwrap(), &BTreeMap::new()),
            BTreeSet::from(["start"])
        );
        Ok(())
    }

    #[test]
    fn earlier_requires_a_valid_version_two_predecessor() -> Result<()> {
        let base = json!({"version":2,"story_sha256":"","milestones":[
            {"id":"b","reach":"ended","after":{"any":[{"earlier":"a"}]}},
            {"id":"a","reach":"ended"}],"require":"b","win":"ended"});
        assert_eq!(
            serde_json::from_value::<Model>(base.clone())?.order()?,
            [1, 0]
        );
        for (path, bad) in [
            ("/version", json!(1)),
            ("/require", json!({"any":["b",[{"earlier":"a"}]]})),
            ("/milestones/0/after/any/0/earlier", json!("missing")),
            ("/milestones/0/after/any/0/earlier", json!("b")),
        ] {
            let mut model = base.clone();
            *model.pointer_mut(path).unwrap() = bad;
            assert!(
                serde_json::from_value::<Model>(model)?.order().is_err(),
                "{path}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn earlier_controls_first_occurrence_and_machine_entry() -> Result<()> {
        let story = fs::read("target/timed.z3")?;
        let model = json!({"version":2,"milestones":[
            {"id":"both","reach":{"all":["global:3=1","global:4=1"]},
             "after":[{"earlier":"red"},"blue"]},
            {"id":"tick","reach":"global:5=1","after":{"earlier":"red"},
             "execution":{"initial":"watch","states":[{"id":"watch"}]}},
            {"id":"red","reach":"global:3=1"},{"id":"blue","reach":"global:4=1"}],
            "require":"both","win":"global:4=1"});
        let partial = play(&story, model.clone(), json!(["red"]))?;
        assert_eq!(partial["ready"], json!(["tick", "blue"]));
        assert_eq!(partial["blocked"], json!(["both"]));
        assert!(partial["execution"]["tick"].is_null());
        let valid = play(&story, model.clone(), json!(["red", "blue"]))?;
        assert_eq!(valid["passed"], true);
        assert_eq!(valid["execution"]["tick"][0]["at"], 2);
        let early = play(&story, model, json!(["blue", "red", "wait"]))?;
        assert_eq!(early["passed"], false);
        assert_eq!(early["missed"], json!(["both"]));
        assert_eq!(early["early_at"]["both"], 2);
        Ok(())
    }

    #[test]
    fn live_is_only_valid_on_version_two_milestones() -> Result<()> {
        let mut model = json!({"version":1,"story_sha256":"","milestones":[
            {"id":"active","reach":"ended","live":true}],"require":"active","win":"ended"});
        assert!(
            serde_json::from_value::<Model>(model.clone())?
                .order()
                .is_err()
        );
        model["version"] = json!(2);
        serde_json::from_value::<Model>(model)?.order()?;
        Ok(())
    }

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn live_status_changes_without_rewriting_history() -> Result<()> {
        let story = fs::read("target/scheduled.z3")?;
        let mut model = json!({"version":2,"milestones":[
            {"id":"active","reach":"global:5=1","live":true,"before":"global:12=0"},
            {"id":"later","reach":"global:5=3","after":{"earlier":"active"}}],
            "require":["active","later"],"win":"global:8>=2"});
        let lost = play(&story, model.clone(), json!(["fetch", "rest"]))?;
        assert_eq!(lost["required"], false);
        assert_eq!(lost["met_at"], json!({"active":1,"later":2}));
        assert_eq!(lost["live_missing"], json!(["active"]));
        assert_eq!(lost["ready"], json!(["active"]));
        assert_eq!(lost["needs_preparation"], json!([]));
        let regained = play(&story, model.clone(), json!(["fetch", "rest", "fetch"]))?;
        assert_eq!(regained["passed"], true, "{regained}");
        assert_eq!(regained["met_at"], lost["met_at"]);
        assert_eq!(regained["live_missing"], json!([]));
        model["require"] = json!({"any":["active","later"]});
        assert_eq!(
            play(&story, model, json!(["fetch", "rest"]))?["passed"],
            true
        );
        Ok(())
    }

    #[test]
    fn reject_bad_graphs() -> Result<()> {
        let base = json!({"version":1,"story_sha256":"","milestones":[
            {"id":"a","reach":"ended"},{"id":"b","reach":"ended","after":["a"]}],
            "require":["b"],"win":"ended"});
        for gate in [json!([]), json!("b"), json!({"any":["a","missing"]})] {
            let mut model = base.clone();
            model["milestones"][0]["after"] = gate;
            assert!(serde_json::from_value::<Model>(model)?.order().is_err());
        }
        for id in ["", "b"] {
            let mut model = base.clone();
            model["milestones"][0]["id"] = json!(id);
            assert!(serde_json::from_value::<Model>(model)?.order().is_err());
        }
        assert!(serde_json::from_value::<Action>(json!({"key":"enter","tick":true})).is_err());
        Ok(())
    }
}

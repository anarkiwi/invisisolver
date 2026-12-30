//! Compare grammar hypotheses with live dispatches and whole-turn changes.
use super::*;
use crate::vm::{Delta, Turn};

struct Capture<'a> {
    watch: Watch<'a>,
    bindings: Vec<Binding>,
}

impl<'a> Capture<'a> {
    fn new(d: &'a Dispatch) -> Self {
        Self {
            watch: Watch { d, entered: false },
            bindings: vec![],
        }
    }
}

impl Observer for Capture<'_> {
    const STEPS: bool = true;
    fn step(&mut self, vm: &Machine, pc: u32) -> bool {
        if !self.watch.step(vm, pc) {
            self.bindings.push(self.watch.d.binding(vm, pc));
            self.watch.entered = false;
        }
        true
    }
}

impl Intent {
    fn matches(self, b: &Binding) -> bool {
        self.action == b.intent.action
            && self.direct == b.intent.direct
            && self.indirect == b.intent.indirect
            && (self.actor.is_none() || self.actor == b.intent.actor)
    }
}

pub(super) fn inverse(
    game: &Game,
    ir: &Value,
    options: &Options,
    intent: Intent,
    dispatch: &Dispatch,
    prompt: &State,
    startup_enters: usize,
) -> Result<Value> {
    ensure!(
        intent.actor.is_none() || dispatch.actor.is_some(),
        "cannot verify an addressed binding without a unique actor global"
    );
    let syntax = Syntax::new(ir);
    let mut config = Game::config(options.seed);
    config.text = false;
    let mut vm = Machine::new(game.program.clone(), config);
    let before = prompt.snapshot().memory();
    let candidates = syntax.candidates(intent);
    let total = candidates.len();
    let mut attempts = Vec::with_capacity(total);
    let mut matched = 0;
    let start = Instant::now();
    for input in candidates {
        vm.restore(prompt.snapshot()).expect("same story");
        let mut trace = Capture::new(dispatch);
        let outcome = match vm.give(&Input::Line(input.clone())) {
            Ok(()) => match vm.run(&mut trace, INSTRUCTIONS) {
                Stop::Line { .. } if trace.watch.entered && trace.bindings.is_empty() => {
                    "intercepted"
                }
                Stop::Line { .. } => "line",
                Stop::Key { .. } => "key",
                Stop::Quit => "quit",
                Stop::Fault(_) => "fault",
                Stop::Budget => "budget",
                Stop::Observer => unreachable!(),
            },
            Err(InputError::Long) => "too_long",
            Err(e) => bail!("expected line input: {e:?}"),
        };
        let hit = trace.bindings.iter().any(|b| intent.matches(b));
        matched += usize::from(hit);
        let changes = matches!(outcome, "line" | "intercepted" | "key" | "quit")
            .then(|| Delta::between(&before, vm.memory(), game.objects()));
        attempts.push(json!({
            "input":input, "matched":hit, "outcome":outcome,
            "dispatches":trace.bindings, "changes":changes
        }));
        let n = attempts.len();
        if n.is_power_of_two() || n == total {
            eprintln!(
                "parser {n}/{total} candidates, {matched} matches, {:.1} commands/s",
                n as f64 / start.elapsed().as_secs_f64()
            );
        }
    }
    Ok(json!({
        "story_sha256":ir["story"]["sha256"], "seed":options.seed,
        "prefix_length":options.prefix.len(), "startup_enters":startup_enters,
        "requested":intent, "candidates":total, "matched":matched, "attempts":attempts
    }))
}

#[derive(Default, serde::Serialize)]
struct Counts {
    turns: usize,
    dispatched: usize,
    intercepted: usize,
    multiple: usize,
    modeled: usize,
    ambiguous: usize,
    matched: usize,
    mismatched: usize,
    unverifiable: usize,
    undispatched: usize,
    moved: usize,
    flags_changed: usize,
    globals_changed: usize,
}

#[derive(Default, serde::Serialize)]
struct Issue {
    #[serde(flatten)]
    counts: BTreeMap<&'static str, usize>,
    requests: BTreeSet<String>,
}

pub(crate) struct Grounding {
    dispatch: Dispatch,
    syntax: Syntax,
    candidates: BTreeMap<usize, Vec<Intent>>,
    observed: BTreeSet<Intent>,
    actions: BTreeSet<u16>,
    counts: Counts,
    unresolved: BTreeMap<String, Issue>,
    before: Vec<u8>,
}

impl Grounding {
    pub(crate) fn new(ir: &Value, game: &Game) -> Result<Self> {
        Ok(Self {
            dispatch: Dispatch::new(ir, game)?,
            syntax: Syntax::new(ir),
            candidates: BTreeMap::new(),
            observed: BTreeSet::new(),
            actions: BTreeSet::new(),
            counts: Counts::default(),
            unresolved: BTreeMap::new(),
            before: vec![],
        })
    }

    pub(crate) fn execute<O: Observer>(
        &mut self,
        vm: &mut Vm,
        watch: &BTreeSet<usize>,
        observer: O,
        command: (usize, &str),
        actor: Option<u16>,
        trace: bool,
    ) -> Result<(Turn, O)> {
        let (id, line) = command;
        let mem = vm.memory();
        self.before.clear();
        self.before
            .extend_from_slice(&mem[..vm.game.program.story().layout().static_base as usize]);
        vm.line(line)?;
        let (turn, (capture, observer)) =
            vm.observed(watch, (Capture::new(&self.dispatch), observer))?;
        let changes = Delta::between(&self.before, vm.memory(), vm.game.objects());
        let intents = self
            .candidates
            .entry(id)
            .or_insert_with(|| self.syntax.intents(line));
        let bindings = capture.bindings;
        let counts = &mut self.counts;
        counts.turns += 1;
        counts.moved += usize::from(!changes.moves.is_empty());
        counts.flags_changed += usize::from(!changes.flags.is_empty());
        counts.globals_changed += usize::from(!changes.globals.is_empty());
        counts.dispatched += usize::from(!bindings.is_empty());
        counts.multiple += usize::from(bindings.len() > 1);
        counts.intercepted += usize::from(
            bindings.is_empty() && capture.watch.entered && !turn.ended && !vm.asks_key(),
        );
        for b in &bindings {
            self.observed.insert(b.intent);
            if self.syntax.supports(b.intent.action) {
                self.actions.insert(b.intent.action);
            }
        }
        counts.modeled += usize::from(!intents.is_empty());
        counts.ambiguous += usize::from(intents.len() > 1);
        let issue = if intents.is_empty() {
            Some("unmodeled")
        } else if bindings.is_empty() {
            counts.undispatched += 1;
            Some("undispatched")
        } else if self.dispatch.actor.is_none()
            && (actor.is_some() || intents.iter().any(|i| i.actor.is_some()))
        {
            counts.unverifiable += 1;
            Some("unverifiable")
        } else if bindings.iter().any(|b| {
            actor.is_none_or(|a| Some(a) == b.intent.actor) && intents.iter().any(|i| i.matches(b))
        }) {
            counts.matched += 1;
            None
        } else {
            counts.mismatched += 1;
            Some("mismatched")
        };
        if let Some(reason) = issue {
            let failure = self.unresolved.entry(line.to_owned()).or_default();
            *failure.counts.entry(reason).or_default() += 1;
            for i in intents.iter() {
                if let (Some(actual), Some(expected)) = (i.actor, actor)
                    && actual != expected
                {
                    continue;
                }
                let who = actor.or(i.actor).unwrap_or_default();
                failure
                    .requests
                    .insert(format!("{who}:{}:{}:{}", i.action, i.direct, i.indirect));
            }
        }
        if trace {
            eprintln!(
                "{}",
                json!({"command":line,"actor":actor,"intents":intents,"dispatches":bindings,"changes":changes})
            );
        }
        Ok((turn, observer))
    }

    pub(crate) fn report(&self) -> Value {
        let mut report = json!(self.counts);
        report["unresolved"] = json!(self.unresolved);
        report["bindings"] = self.observed.len().into();
        report["grammar_actions"] = self.syntax.actions().into();
        report["observed_actions"] = self.actions.len().into();
        report
    }
}

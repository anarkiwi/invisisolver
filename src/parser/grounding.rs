//! Compare grammar hypotheses with live dispatches and whole-turn changes.
use super::*;
use crate::{
    search::Inputs,
    vm::{Delta, Turn},
};
use dezorkify::Mask;
use std::rc::Rc;

// A branch inherits only refusals with an unchanged input and output footprint.
#[derive(Clone, Default)]
pub(crate) struct Blocked(BTreeMap<usize, Rc<Inputs>>);

impl Blocked {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn contains(&self, id: usize) -> bool {
        self.0.contains_key(&id)
    }

    fn wake(&mut self, before: &[u8], after: &[u8], volatile: bool) -> usize {
        let count = self.0.len();
        self.0
            .retain(|_, deps| !volatile && deps.unchanged(before, after, true));
        count - self.0.len()
    }
}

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
    stable_refusals: usize,
    reactivated: usize,
}

#[derive(Default, serde::Serialize)]
struct Issue {
    #[serde(flatten)]
    counts: BTreeMap<&'static str, usize>,
    requests: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    prerequisites: BTreeMap<String, BTreeSet<String>>,
}

pub(crate) struct Grounding {
    dispatch: Dispatch,
    pub(crate) syntax: Syntax,
    candidates: BTreeMap<usize, Vec<Intent>>,
    observed: BTreeSet<Intent>,
    actions: BTreeSet<u16>,
    counts: Counts,
    unresolved: BTreeMap<String, Issue>,
    pub(crate) before: Vec<u8>,
    control: Mask,
    pub(crate) blocked: Blocked,
    pub(crate) refused: Vec<Intent>,
    pub(crate) hit: Option<Intent>,
    pub(crate) delivered: Option<u16>,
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
            control: Mask::new(
                std::slice::from_ref(&(0..game.program.story().layout().static_base)),
                false,
            ),
            blocked: Blocked::default(),
            refused: vec![],
            hit: None,
            delivered: None,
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
        let previous = vm.state();
        vm.line(line)?;
        let (turn, ((capture, inputs), observer)) = vm.observed(
            watch,
            (
                (
                    Capture::new(&self.dispatch),
                    crate::search::Inputs::default(),
                ),
                observer,
            ),
        )?;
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
        self.hit = bindings
            .iter()
            .find(|b| {
                actor.is_none_or(|a| Some(a) == b.intent.actor)
                    && intents.iter().any(|i| i.matches(b))
            })
            .map(|b| b.intent);
        self.delivered = self
            .hit
            .filter(|b| b.indirect != 0 && changes.moves.get(&b.direct) == Some(&b.indirect))
            .map(|b| b.indirect);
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
        } else if self.hit.is_some() {
            counts.matched += 1;
            None
        } else {
            counts.mismatched += 1;
            Some("mismatched")
        };
        self.refused.clear();
        let failed = matches!(issue, Some("mismatched" | "undispatched"))
            && actor.is_none()
            && intents
                .iter()
                .any(|i| i.direct != 0 && !self.syntax.movement(i.action));
        if failed || !self.blocked.is_empty() {
            let volatile = turn.random
                || inputs.reset
                || turn.ended
                || vm.asks_key()
                || !previous
                    .snapshot()
                    .same_without(vm.state().snapshot(), &self.control);
            let after = vm.memory();
            counts.reactivated += self.blocked.wake(&self.before, after, volatile);
            if failed {
                self.refused
                    .extend(intents.iter().filter(|i| !self.syntax.movement(i.action)));
                if !volatile && inputs.unchanged(&self.before, after, false) {
                    self.blocked.0.insert(id, Rc::new(inputs));
                    counts.stable_refusals += 1;
                }
            }
        }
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

    pub(crate) fn prerequisites(
        &mut self,
        line: &str,
        gate: String,
        missing: impl Iterator<Item = String>,
    ) {
        self.unresolved
            .get_mut(line)
            .unwrap()
            .prerequisites
            .entry(gate)
            .or_default()
            .extend(missing);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_follow_dependencies_on_each_branch() {
        let mut inputs = Inputs::default();
        inputs.write(1, 1, 1, 0, 1);
        inputs.read(2, 0, 2, 1);
        inputs.read(2, 9, 1, 0);
        let before = [0, 0, 0];
        assert!(inputs.unchanged(&before, &[0, 1, 0], false));
        assert!(!inputs.unchanged(&before, &[1, 0, 0], false));
        let mut blocked = Blocked::default();
        blocked.0.insert(7, Rc::new(inputs));
        assert_eq!(blocked.wake(&before, &[0, 0, 1], false), 0);
        for (state, volatile) in [([1, 0, 0], false), ([0, 1, 0], false), (before, true)] {
            let mut fork = blocked.clone();
            assert_eq!(fork.wake(&before, &state, volatile), 1);
            assert!(!fork.contains(7));
            assert!(blocked.contains(7));
        }
    }
}

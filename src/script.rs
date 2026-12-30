//! Rhai scripts that read typed game state, predict commands and play a game.
mod plan;
mod walk;
use crate::{
    goal::{self, Test, View},
    objects,
    vm::{Game, Vm},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use plan::{Edge, Order, Task, Upkeep};
use rayon::prelude::*;
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, FnPtr, INT, NativeCallContext, Scope};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    ops::RangeInclusive,
    rc::Rc,
    sync::Arc,
};
use walk::walk;

const PRELUDE: &str = include_str!("prelude.rhai");
/// Bounds that end a script which waits for something that cannot happen.
const COMMANDS: usize = 3000;
const OPERATIONS: u64 = 200_000_000;
const PREDICTIONS: usize = if cfg!(test) { 10_000 } else { 400_000 };
/// Harmless commands typed in a row before a bad turn is accepted.
const DODGES: usize = 20;

type Outcome<T> = std::result::Result<T, Box<EvalAltResult>>;

fn raise<T>(result: Result<T>) -> Outcome<T> {
    result.map_err(|e| format!("{e:#}").into())
}

/// What a script gives the story when it stops.
#[derive(Clone)]
pub(crate) enum Input {
    Line(String),
    Key(String, u8),
    /// Time that passes until the timer of the prompt runs.
    Tick,
}

impl Input {
    pub(crate) fn key(name: &str) -> Result<Self> {
        let named = match name {
            "enter" => Some(13),
            "escape" => Some(27),
            "delete" => Some(8),
            "up" => Some(129),
            "down" => Some(130),
            "left" => Some(131),
            "right" => Some(132),
            "space" => Some(b' '),
            _ => match name.as_bytes() {
                [byte @ b'!'..=b'~'] => Some(*byte),
                [b'f', number @ ..] => std::str::from_utf8(number)?
                    .parse()
                    .ok()
                    .filter(|n| (1..=12).contains(n))
                    .map(|n: u8| 132 + n),
                _ => None,
            },
        };
        let key = named.with_context(|| format!("unknown key {name:?}"))?;
        Ok(Self::Key(name.to_owned(), key))
    }

    pub(crate) fn give(&self, vm: &mut Vm) -> Result<()> {
        match self {
            Self::Line(text) => vm.line(text),
            Self::Key(name, key) => vm.key(name, *key),
            Self::Tick => vm.tick(),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Line(text) => text.clone(),
            Self::Key(name, _) => format!("<{name}>"),
            Self::Tick => "<time>".into(),
        }
    }
}

/// What a script has declared about the turns to come. Predictions put it back.
#[derive(Clone, Default)]
struct Rules {
    /// The player's object.
    actor: Option<u16>,
    lose: Option<FnPtr>,
    handlers: Vec<(String, FnPtr, FnPtr)>,
    handling: bool,
    /// A condition to keep out of, and commands that pass a turn instead.
    avoid: Option<(FnPtr, Array)>,
}

struct Player {
    game: Arc<Game>,
    seed: u32,
    vm: Vm,
    tests: HashMap<String, Rc<Test>>,
    ids: HashMap<String, u16>,
    watch: BTreeSet<usize>,
    goal: Vec<Rc<Test>>,
    rules: Rules,
    /// Nesting of predictions, which leave no record.
    depth: usize,
    /// The game refused to go on, as opposed to an error in the script.
    stuck: bool,
    /// Commands typed, and commands run in all.
    acts: usize,
    steps: usize,
    /// How many commands may run in all.
    limit: usize,
    text: String,
    visited: BTreeSet<usize>,
    ended: bool,
    turns: Vec<Value>,
    order: Order,
    /// Declared tasks that have not started, and every constraint so far.
    tasks: Vec<Task>,
    edges: Vec<Edge>,
    upkeep: Vec<Upkeep>,
    /// The nesting of predictions in which tasks are tried out for the needs in `open`.
    trying: usize,
    open: Vec<Upkeep>,
    /// Commands typed since the player began to try them out.
    tried: usize,
    /// The need that became due while a task was tried out.
    due: Option<Upkeep>,
    /// The task that runs now.
    task: Option<String>,
}

impl Player {
    fn new(game: Arc<Game>, seed: u32, order: Order) -> Self {
        Self {
            vm: Vm::new(&game, seed),
            game,
            tests: HashMap::new(),
            ids: HashMap::new(),
            watch: BTreeSet::new(),
            goal: vec![],
            rules: Rules::default(),
            depth: 0,
            stuck: false,
            acts: 0,
            steps: 0,
            limit: PREDICTIONS,
            text: String::new(),
            visited: BTreeSet::new(),
            ended: false,
            turns: vec![],
            order,
            tasks: vec![],
            edges: vec![],
            upkeep: vec![],
            trying: 0,
            open: vec![],
            tried: 0,
            due: None,
            task: None,
            seed,
        }
    }

    /// Declare a need, unless the run leaves it out.
    fn provide(&mut self, name: &str, due: FnPtr, step: FnPtr) -> Result<()> {
        ensure!(
            self.upkeep.iter().all(|need| need.name != name),
            "two needs are named {name:?}"
        );
        if !matches!(&self.order, Order::Neglected(other) if other == name) {
            self.upkeep.push(Upkeep {
                name: name.to_owned(),
                due,
                step,
            });
        }
        Ok(())
    }

    fn test(&mut self, atom: &str) -> Result<Rc<Test>> {
        if let Some(test) = self.tests.get(atom) {
            return Ok(test.clone());
        }
        let test = Rc::new(Test::atom(atom, self.game.story(), &self.vm)?);
        self.tests.insert(atom.to_owned(), test.clone());
        Ok(test)
    }

    fn check(&self, test: &Test) -> bool {
        test.holds(&View {
            vm: &self.vm,
            text: &self.text,
            visited: &self.visited,
            ended: self.ended,
        })
    }

    /// Whether every goal holds after the last command.
    fn won(&self) -> bool {
        self.goal.iter().all(|test| self.check(test))
    }

    fn holds(&mut self, atom: &str) -> Result<bool> {
        let test = self.test(atom)?;
        let mut needs = BTreeSet::new();
        test.addresses(&mut needs);
        ensure!(
            needs.is_subset(&self.watch),
            "{atom} is only known if the script starts with win or watch"
        );
        Ok(self.check(&test))
    }

    fn watch(&mut self, atom: &str) -> Result<Rc<Test>> {
        let test = self.test(atom)?;
        test.addresses(&mut self.watch);
        Ok(test)
    }

    fn id(&mut self, name: &str) -> Result<u16> {
        if let Some(&id) = self.ids.get(name) {
            return Ok(id);
        }
        let id = objects::resolve(name, &self.vm)?;
        self.ids.insert(name.to_owned(), id);
        Ok(id)
    }

    fn name(&self, id: u16) -> String {
        match id {
            0 => String::new(),
            _ => self.vm.name(id),
        }
    }

    fn actor(&self) -> Result<u16> {
        self.rules
            .actor
            .context("declare the player's object with player")
    }

    /// Whether an object is directly inside another.
    fn within(&mut self, object: &str, holder: u16) -> Result<bool> {
        let id = self.id(object)?;
        Ok(holder != 0 && objects::parent(self.vm.memory(), id) == holder)
    }

    /// Fail unless the current room is known.
    fn placed(&self) -> Result<()> {
        match self.game.version() {
            3 => Ok(()),
            _ => self.actor().map(drop),
        }
    }

    fn global(&self, slot: INT) -> Result<INT> {
        ensure!((0..240).contains(&slot), "expected a global below 240");
        Ok(goal::global(self.vm.memory(), slot as u8).into())
    }

    /// An unsigned number of one or two bytes. Addresses in globals can be negative words.
    fn memory(&self, at: INT, size: usize) -> Result<INT> {
        let at = if at < 0 { at + 0x10000 } else { at };
        let bytes = usize::try_from(at)
            .ok()
            .and_then(|at| self.vm.memory().get(at..at + size))
            .context("address outside the story")?;
        Ok(bytes.iter().fold(0, |n, &b| n << 8 | INT::from(b)))
    }

    /// Minutes since midnight.
    fn clock(&self) -> Result<INT> {
        ensure!(goal::timed(self.game.story()), "this story shows no time");
        Ok(60 * self.global(1)? + self.global(2)?)
    }

    /// Run to the next prompt and record what the turn changed.
    fn advance(&mut self, input: Option<&Input>) -> Result<()> {
        let before = (self.depth == 0).then(|| self.vm.memory().to_vec());
        self.steps += 1;
        ensure!(
            self.steps <= self.limit,
            "gave up after {} predicted commands",
            self.limit
        );
        if let Some(input) = input {
            ensure!(!self.ended, "story ended before {:?}", input.label());
            ensure!(
                self.turns.len() <= COMMANDS,
                "gave up after {COMMANDS} commands"
            );
            input.give(&mut self.vm)?;
        }
        let turn = self.vm.run(&self.watch)?;
        (self.text, self.visited, self.ended) = (turn.text, turn.visited, turn.ended);
        let Some(before) = before else {
            return Ok(());
        };
        let after = self.vm.memory();
        let (mut moved, mut flags) = (Vec::new(), Vec::new());
        for id in 1..=self.game.objects() {
            let (old, new) = (objects::parent(&before, id), objects::parent(after, id));
            if old != new {
                moved.push(json!([self.name(id), self.name(old), self.name(new)]));
            }
            let changes = objects::flipped(&before, after, id);
            flags.extend(changes.map(|(bit, set)| json!([self.name(id), bit, u8::from(set)])));
        }
        let globals: BTreeMap<_, _> = (0..240u8)
            .map(|slot| {
                (
                    slot,
                    (goal::global(&before, slot), goal::global(after, slot)),
                )
            })
            .filter(|(_, (old, new))| old != new)
            .collect();
        self.turns.push(json!({
            "task": self.task,
            "command": input.map(Input::label),
            "input": input.map(|step| match step {
                Input::Line(text)=>json!(text),
                Input::Key(name,_)=>json!({"key":name}),
                Input::Tick=>json!({"tick":true}),
            }),
            "room": (!self.ended).then(|| self.name(self.here())),
            "moved": moved,
            "flags": flags,
            "globals": globals,
            "random": turn.random,
            "prompt": format!("{:x}", self.vm.pc()),
            "ended": self.ended,
            "text": self.text,
            "status": self.vm.status(),
        }));
        Ok(())
    }

    /// Whether the story waits for a single key.
    fn asks_key(&self) -> bool {
        !self.ended && self.vm.asks_key()
    }

    /// The current room, which a V3 story keeps in its first global for the status line, or 0
    /// while the player's object is not known.
    fn here(&self) -> u16 {
        let mem = self.vm.memory();
        match self.game.version() {
            3 => goal::global(mem, 0) as u16,
            _ => self.rules.actor.map_or(0, |id| objects::room(mem, id)),
        }
    }
}

type Shared = Rc<RefCell<Player>>;

/// Report that the game cannot go on, which a prediction turns into an empty answer.
fn halt<T>(player: &Shared, result: Result<T>) -> Outcome<T> {
    player.borrow_mut().stuck |= result.is_err();
    raise(result)
}

/// Run script code on a copy of the game. No borrow is held while script code runs.
fn predict(player: &Shared, run: impl FnOnce() -> Outcome<Dynamic>) -> Outcome<Dynamic> {
    let (state, text, visited, rules, goals) = {
        let mut now = player.borrow_mut();
        if now.ended {
            return Ok(Dynamic::UNIT);
        }
        now.depth += 1;
        now.stuck = false;
        (
            now.vm.state(),
            now.text.clone(),
            now.visited.clone(),
            now.rules.clone(),
            now.goal.len(),
        )
    };
    let result = run();
    let mut now = player.borrow_mut();
    now.vm.restore(&state);
    (now.text, now.visited, now.ended) = (text, visited, false);
    now.rules = rules;
    now.goal.truncate(goals);
    now.depth -= 1;
    // Running out of predictions ends the script instead.
    if std::mem::take(&mut now.stuck) && result.is_err() && now.steps <= now.limit {
        return Ok(Dynamic::UNIT);
    }
    result
}

/// Whether typing a command now leads straight to the condition.
fn leads(
    player: &Shared,
    context: &NativeCallContext,
    input: &Input,
    condition: &FnPtr,
) -> Outcome<bool> {
    let answer = predict(player, || {
        let result = player.borrow_mut().advance(Some(input));
        halt(player, result)?;
        condition
            .call_within_context::<bool>(context, ())
            .map(Dynamic::from)
    })?;
    Ok(answer.as_bool().unwrap_or(true))
}

/// Type a command, passing turns first while it would lead somewhere to avoid.
fn turn(player: &Shared, context: &NativeCallContext, input: &Input) -> Outcome<()> {
    let avoid = player
        .borrow()
        .rules
        .avoid
        .clone()
        .filter(|_| !player.borrow().ended);
    if let Some((condition, options)) = avoid {
        for _ in 0..DODGES {
            if !leads(player, context, input, &condition)? {
                break;
            }
            let mut safe = None;
            for option in &options {
                let option = Input::Line(option.to_string());
                if !leads(player, context, &option, &condition)? {
                    safe = Some(option);
                    break;
                }
            }
            match safe {
                Some(option) => settle(player, context, &option)?,
                None => break,
            }
        }
    }
    settle(player, context, input)
}

/// Type one command, let the script react and count the command for the task that is tried out.
fn settle(player: &Shared, context: &NativeCallContext, input: &Input) -> Outcome<()> {
    react(player, context, input)?;
    // Only the course of the task counts, not what the task predicts itself.
    let open = {
        let mut now = player.borrow_mut();
        let counts = now.depth > 0 && now.trying == now.depth && !now.ended;
        now.tried += usize::from(counts);
        if counts { now.open.clone() } else { vec![] }
    };
    if player.borrow().tried > COMMANDS {
        let error = anyhow!("gave up after {COMMANDS} commands of the tasks ahead");
        return halt(player, Err(error));
    }
    if let Some(need) = due(&open, context)? {
        let error = anyhow!("{} is due", need.name);
        player.borrow_mut().due = Some(need);
        return halt(player, Err(error));
    }
    Ok(())
}

/// Type one command, then let the script react.
fn react(player: &Shared, context: &NativeCallContext, input: &Input) -> Outcome<()> {
    let result = player.borrow_mut().advance(Some(input));
    halt(player, result)?;
    player.borrow_mut().acts += 1;
    let lose = player.borrow().rules.lose.clone();
    if let Some(lose) = lose
        && lose.call_within_context::<bool>(context, ())?
    {
        return halt(player, Err(anyhow!("lost")));
    }
    if player.borrow().rules.handling {
        return Ok(());
    }
    player.borrow_mut().rules.handling = true;
    let handlers = player.borrow().rules.handlers.clone();
    let result: Outcome<()> = handlers.iter().try_for_each(|(_, when, body)| {
        if !player.borrow().ended && when.call_within_context::<bool>(context, ())? {
            let _ = body.call_within_context::<Dynamic>(context, ())?;
        }
        Ok(())
    });
    player.borrow_mut().rules.handling = false;
    result
}

/// The first need that is due now.
fn due(needs: &[Upkeep], context: &NativeCallContext) -> Outcome<Option<Upkeep>> {
    for need in needs {
        if need.due.call_within_context::<bool>(context, ())? {
            return Ok(Some(need.clone()));
        }
    }
    Ok(None)
}

fn call(context: &NativeCallContext, body: &FnPtr) -> Outcome<Dynamic> {
    body.call_within_context(context, ())
}

/// Try out the first of some tasks, and the next ones for as long as a need cannot be met between
/// them. Returns the need that becomes due on the way.
fn foresee(
    player: &Shared,
    context: &NativeCallContext,
    needs: &[Upkeep],
    tasks: &[&Task],
) -> Outcome<Option<Upkeep>> {
    let before = {
        let mut now = player.borrow_mut();
        let depth = now.depth + 1;
        now.tried = 0;
        (
            std::mem::replace(&mut now.trying, depth),
            std::mem::replace(&mut now.open, needs.to_vec()),
            now.task.clone(),
        )
    };
    let mut first = true;
    let tried = predict(player, || {
        for task in tasks {
            if !first {
                let (open, met) = needs.iter().cloned().partition(|need| {
                    let met = predict(player, || call(context, &need.step).map(|_| Dynamic::TRUE));
                    !met.is_ok_and(|met| met.is_bool())
                });
                if Vec::is_empty(&open) || player.borrow().ended {
                    break;
                }
                player.borrow_mut().open = open;
                meet(player, context, &met, &[task])?;
            }
            let _ = call(context, &task.body)?;
            first = false;
        }
        Ok(Dynamic::UNIT)
    });
    let mut now = player.borrow_mut();
    (now.trying, now.open, now.task) = before;
    now.tried = 0;
    let need = now.due.take();
    // Trouble in a later task is reported when its turn comes.
    if first && need.is_none() {
        let _ = tried?;
    }
    Ok(need)
}

/// Meet every need that would otherwise become due before there is another chance.
fn meet(
    player: &Shared,
    context: &NativeCallContext,
    needs: &[Upkeep],
    tasks: &[&Task],
) -> Outcome<()> {
    let mut last = None;
    loop {
        player.borrow_mut().task = Some(tasks[0].name.clone());
        if needs.is_empty() {
            break;
        }
        let need = match due(needs, context)? {
            None => foresee(player, context, needs, tasks)?,
            need => need,
        };
        let Some(need) = need else { break };
        if last.as_ref() == Some(&need.name) {
            let error = anyhow!("{} cannot wait until {} is done", need.name, tasks[0].name);
            return raise(Err(error));
        }
        player.borrow_mut().task = Some(need.name.clone());
        let _ = call(context, &need.step)?;
        last = Some(need.name);
    }
    Ok(())
}

/// Run the declared tasks in the order that was asked for.
fn solve(player: &Shared, context: &NativeCallContext) -> Outcome<()> {
    let tasks = {
        let mut now = player.borrow_mut();
        raise(if now.task.is_none() && now.depth == 0 {
            Ok(())
        } else {
            Err(anyhow!("solve cannot run inside a task or a prediction"))
        })?;
        std::mem::take(&mut now.tasks)
    };
    let order = {
        let now = player.borrow();
        let names: Vec<_> = tasks.iter().map(|t| (&t.name[..], &t.after[..])).collect();
        raise(plan::schedule(&names, &now.order, now.seed))?
    };
    let tasks: Vec<_> = order.into_iter().map(|i| &tasks[i]).collect();
    let needs = player.borrow().upkeep.clone();
    for (i, task) in tasks.iter().enumerate() {
        meet(player, context, &needs, &tasks[i..])?;
        let _ = call(context, &task.body)?;
    }
    player.borrow_mut().task = None;
    Ok(())
}

/// The language a script sees: Rhai plus typed state and commands, without files, modules or eval.
fn engine(player: &Shared) -> Engine {
    let mut engine = Engine::new();
    engine
        .set_max_operations(OPERATIONS)
        .set_max_call_levels(64)
        .set_max_expr_depths(128, 128)
        .disable_symbol("eval")
        .on_print(|text| eprintln!("{text}"));
    macro_rules! host {
        ($name:literal, |$p:ident $(, $arg:ident: $kind:ty)*| $body:expr) => {{
            let shared = player.clone();
            engine.register_fn($name, move |$($arg: $kind),*| {
                #[allow(unused_mut)]
                let mut $p = shared.borrow_mut();
                raise($body)
            });
        }};
    }
    host!(
        "story",
        |p, sha: &str| if sha == p.game.program.story().sha256() {
            Ok(())
        } else {
            Err(anyhow!("script is for another story"))
        }
    );
    host!("win", |p, atom: &str| p
        .watch(atom)
        .map(|test| p.goal.push(test)));
    host!("watch", |p, atom: &str| p.watch(atom).map(drop));
    host!("holds", |p, atom: &str| p.holds(atom));
    host!("player", |p, object: &str| p
        .id(object)
        .map(|id| p.rules.actor = Some(id)));
    host!("carry", |p, object: &str| p
        .actor()
        .and_then(|actor| p.within(object, actor)));
    host!("here", |p, object: &str| {
        let room = p.here();
        p.placed().and_then(|()| p.within(object, room))
    });
    host!("flag", |p, object: &str, bit: INT| p.id(object).and_then(
        |id| {
            let mem = p.vm.memory();
            let limit = objects::attributes(mem);
            ensure!(
                (0..limit.into()).contains(&bit),
                "expected an attribute below {limit}"
            );
            Ok(objects::flag(mem, id, bit as u8))
        }
    ));
    host!("within", |p, object: &str, holder: &str| p
        .id(holder)
        .and_then(|holder| p.within(object, holder)));
    host!("holder", |p, object: &str| p
        .id(object)
        .map(|id| p.name(objects::parent(p.vm.memory(), id))));
    host!("room", |p| p.placed().map(|()| p.name(p.here())));
    host!("in_room", |p, room: &str| p.placed().and_then(|()| {
        if room.starts_with('#') {
            return p.id(room).map(|id| id == p.here());
        }
        let known = (1..=p.game.objects()).any(|id| p.vm.name(id) == room);
        ensure!(known, "unknown room {room:?}");
        Ok(!p.ended && p.name(p.here()) == room)
    }));
    host!("peek", |p, slot: INT| p.global(slot));
    host!("word", |p, at: INT| p.memory(at, 2));
    host!("byte", |p, at: INT| p.memory(at, 1));
    host!("prop", |p, object: &str, number: INT| p
        .id(object)
        .and_then(|id| {
            objects::property(p.vm.memory(), id, number.try_into()?)
                .map(INT::from)
                .with_context(|| format!("{object} has no numeric property {number}"))
        }));
    host!("clock", |p| p.clock());
    host!("asks_key", |p| anyhow::Ok(p.asks_key()));
    host!("ended", |p| anyhow::Ok(p.ended));
    host!("lose", |p, when: FnPtr| {
        p.rules.lose = Some(when);
        anyhow::Ok(())
    });
    host!("on", |p, name: &str, when: FnPtr, body: FnPtr| {
        p.rules.handlers.retain(|h| h.0 != name);
        p.rules.handlers.push((name.to_owned(), when, body));
        anyhow::Ok(())
    });
    host!("off", |p, name: &str| {
        p.rules.handlers.retain(|h| h.0 != name);
        anyhow::Ok(())
    });
    host!("avoid", |p, condition: FnPtr, options: Array| {
        p.rules.avoid = Some((condition, options));
        anyhow::Ok(())
    });
    host!("task", |p, name: &str, after: Array, body: FnPtr| {
        let after: Vec<_> = after.iter().map(ToString::to_string).collect();
        p.edges.extend(after.iter().map(|other| Edge {
            task: name.to_owned(),
            after: other.clone(),
        }));
        p.tasks.push(Task {
            name: name.to_owned(),
            after,
            body,
        });
        anyhow::Ok(())
    });
    host!("upkeep", |p, name: &str, due: FnPtr, step: FnPtr| p
        .provide(name, due, step));
    host!("won", |p| anyhow::Ok(p.won()));
    // These call back into the script, so they borrow the player only while no script code runs.
    macro_rules! act {
        ($name:literal, |$p:ident, $context:ident $(, $arg:ident: $kind:ty)*| $body:expr) => {{
            let shared = player.clone();
            engine.register_fn($name, move |$context: NativeCallContext $(, $arg: $kind)*| {
                let $p = &shared;
                $body
            });
        }};
    }
    act!("predict", |p, context, body: FnPtr| predict(p, || {
        body.call_within_context::<Dynamic>(&context, ())
    }));
    act!("solve", |p, context| solve(p, &context));
    act!("cmd", |p, context, text: &str| turn(
        p,
        &context,
        &Input::Line(text.to_owned())
    ));
    act!("cmd", |p, context, list: Array| list.iter().try_for_each(
        |text| turn(p, &context, &Input::Line(text.to_string()))
    ));
    act!("key", |p, context, name: &str| turn(
        p,
        &context,
        &raise(Input::key(name))?
    ));
    act!("tick", |p, context| turn(p, &context, &Input::Tick));
    act!("walk", |p, context, to: &str| walk(
        p,
        &context,
        to,
        &Array::new()
    ));
    act!("walk", |p, context, to: &str, avoid: Array| walk(
        p, &context, to, &avoid
    ));
    engine
}

struct Run {
    passed: bool,
    row: Value,
    edges: Vec<Edge>,
    needs: Vec<String>,
    steps: usize,
}

fn play(game: &Arc<Game>, source: &str, seed: u32, trace: bool, order: &Order) -> Run {
    attempt(game, source, seed, trace, order, PREDICTIONS)
}

fn attempt(
    game: &Arc<Game>,
    source: &str,
    seed: u32,
    trace: bool,
    order: &Order,
    limit: usize,
) -> Run {
    let mut player = Player::new(game.clone(), seed, order.clone());
    player.limit = limit;
    let player = Rc::new(RefCell::new(player));
    let engine = engine(&player);
    let result = (|| -> Outcome<()> {
        let library: AST = engine.compile(PRELUDE)?;
        let script = library.merge(&engine.compile(source)?);
        raise(player.borrow_mut().advance(None))?;
        engine.run_ast_with_scope(&mut Scope::new(), &script)
    })();
    let mut player = player.borrow_mut();
    let error = match result {
        Err(error) => Some(error.to_string()),
        Ok(()) if player.goal.is_empty() => Some("the script never called win".to_owned()),
        Ok(()) if !player.tasks.is_empty() => Some("the script never called solve".to_owned()),
        Ok(()) => None,
    };
    let passed = error.is_none() && player.won();
    let mut row = json!({
        "seed": seed,
        "passed": passed,
        "commands": player.turns.len().saturating_sub(1),
        "error": error,
        "task": player.task,
    });
    if trace {
        row["turns"] = json!(player.turns);
    } else if !passed {
        row["last"] = json!(player.turns.last());
    }
    Run {
        passed,
        row,
        edges: std::mem::take(&mut player.edges),
        needs: player.upkeep.drain(..).map(|need| need.name).collect(),
        steps: player.steps,
    }
}

/// A run in another order is lost once it takes this many times the commands of the declared one.
const DETOUR: usize = 5;

/// How many orders a need is left out of for each seed. It limits tasks wherever they stand, and one
/// order may never come near the limit.
const ORDERS: usize = 16;

/// What a run changes, the order that does, and the seeds to play with their limits.
type Trial = (Value, Order, Vec<(u32, usize)>);

/// Turn each constraint round and leave out each upkeep, and report whether the script still wins.
/// A constraint that only some seeds declare is tested on those.
fn explain(game: &Arc<Game>, source: &str, seeds: RangeInclusive<u32>) -> Result<()> {
    let declared: Vec<_> = seeds
        .into_par_iter()
        .map(|seed| (seed, play(game, source, seed, false, &Order::Declared)))
        .collect();
    let mut trials: Vec<Trial> = Vec::new();
    for (seed, run) in declared {
        ensure!(run.passed, "the script fails as declared: {}", run.row);
        let edges = run.edges.into_iter().map(|edge| {
            let row = json!({"task": edge.task, "after": edge.after});
            (row, Order::Reversed(edge))
        });
        let needs = run.needs.into_iter().map(|name| {
            let row = json!({"upkeep": name});
            (row, Order::Neglected(name))
        });
        for (row, order) in edges.chain(needs) {
            let run = (seed, run.steps * DETOUR);
            match trials.iter_mut().find(|trial| trial.0 == row) {
                Some(trial) => trial.2.push(run),
                None => trials.push((row, order, vec![run])),
            }
        }
    }
    for (_, order, seeds) in &mut trials {
        if let (Order::Neglected(_), Some(&(last, _))) = (&*order, seeds.last()) {
            let limit = seeds.iter().map(|run| run.1).max().unwrap_or_default();
            let more = seeds.len() * (ORDERS - 1);
            seeds.extend((last + 1..).take(more).map(|seed| (seed, limit)));
        }
    }
    let rows: Vec<_> = trials
        .into_par_iter()
        .map(|(mut row, order, seeds)| {
            // One loss proves the constraint, so later seeds are not played.
            let mut won = 0;
            let failed = seeds.iter().find_map(|&(seed, limit)| {
                let run = attempt(game, source, seed, false, &order, limit);
                won += usize::from(run.passed);
                (!run.passed).then_some(run.row)
            });
            let error = failed
                .as_ref()
                .map(|row| row["error"].as_str().unwrap_or("the goal is not met"));
            let verdict = match error {
                None => "unneeded",
                Some(error) if error.contains(plan::CYCLE) => "implied",
                Some(_) if won > 0 => "safer",
                Some(_) => "needed",
            };
            row["verdict"] = json!(verdict);
            row["won"] = json!(won);
            row["played"] = json!(won + usize::from(failed.is_some()));
            row["in"] = json!(failed.as_ref().map(|row| &row["task"]));
            row["error"] = json!(error);
            row
        })
        .collect();
    for row in &rows {
        println!("{row}");
    }
    let count = |verdict| rows.iter().filter(|r| r["verdict"] == verdict).count();
    let (needed, safer) = (count("needed"), count("safer"));
    eprintln!("needed {needed}, safer {safer} of {}", rows.len());
    ensure!(
        needed + safer == rows.len(),
        "some constraints or upkeep do nothing"
    );
    Ok(())
}

/// Play a script for each seed. `--trace` includes every turn, `--shuffle` picks an allowed order
/// of the tasks by the seed and `--order` tests the constraints between them.
pub(crate) fn run(story: &[u8], args: &[String]) -> Result<()> {
    let (mut path, mut seeds, mut trace) = (None, 1..=1, false);
    let (mut order, mut test) = (Order::Declared, false);
    for arg in args {
        if let Some(range) = arg.strip_prefix("--seeds=") {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            seeds = first.parse::<u32>()?..=last.parse()?;
        } else if arg == "--trace" {
            trace = true;
        } else if arg == "--shuffle" {
            order = Order::Shuffled;
        } else if arg == "--order" {
            test = true;
        } else if arg.starts_with("--") || path.replace(arg).is_some() {
            bail!("expected SCRIPT [--seeds=A-B] [--trace] [--shuffle] [--order]");
        }
    }
    let source = fs::read_to_string(path.context("no script")?)?;
    let game = Game::new(story)?;
    if test {
        return explain(&game, &source, seeds);
    }
    let runs: Vec<_> = seeds
        .into_par_iter()
        .map(|seed| play(&game, &source, seed, trace, &order))
        .collect();
    for run in &runs {
        println!("{}", run.row);
    }
    let passed = runs.iter().filter(|run| run.passed).count();
    eprintln!("passed {passed}/{}", runs.len());
    ensure!(passed == runs.len(), "script failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: std::ops::Range<u32> = 1..33;

    fn load(name: &str) -> Arc<Game> {
        Game::new(&fs::read(format!("target/{name}.z3")).unwrap()).unwrap()
    }

    /// A script with the player of Zork I declared, on the line where the script starts.
    fn declared(game: &Arc<Game>, source: &str) -> String {
        let player = if game.version() == 3 {
            r#"player("cretin"); "#
        } else {
            ""
        };
        format!("{player}{source}")
    }

    fn error(game: &Arc<Game>, source: &str) -> String {
        let source = &declared(game, source);
        let Run { passed, row, .. } = play(game, source, 1, false, &Order::Declared);
        assert!(!passed, "{source}");
        row["error"].as_str().unwrap_or_default().to_owned()
    }

    fn check(game: &Arc<Game>, source: &str) -> Value {
        let source = &declared(game, source);
        let Run { passed, row, .. } = play(game, source, 1, true, &Order::Declared);
        assert!(passed, "{source}: {}", row["error"]);
        row
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn predictions_win_every_seed() {
        let game = load("zork1");
        let wins = |plan: &str| {
            let source = format!(
                r#"
                player("cretin");
                walk("Behind House");
                cmds("open window; w; w; get lamp; get sword; move rug; open trapdoor; light lamp");
                win("room=The Troll Room");
                let fight = || {{
                    cmds("d; n");
                    while here("troll") && carry("sword") && peek(102) == 0 {{
                        cmd("kill troll with sword");
                    }}
                }};
                let alive = || peek(102) == 0 && carry("sword") && !here("troll");
                {plan}
                fight.call();
                if !alive.call() {{ throw "beaten"; }}
                "#
            );
            SEEDS
                .filter(|&s| play(&game, &source, s, false, &Order::Declared).passed)
                .count()
        };
        let blind = wins("");
        assert!(0 < blind && blind < SEEDS.len(), "{blind}");
        let careful = wins(r#"while !would(fight, alive) { cmd("hello"); }"#);
        assert_eq!(careful, SEEDS.len());
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn predictions_leave_no_trace() {
        let game = load("zork1");
        let plan = r#"win("in=leaflet:cretin");"#;
        let moves = r#"cmds("open mailbox; get leaflet");"#;
        let look = r#"
            let seen = predict(|| {
                on("never", || true, || cmd("wait"));
                lose(|| false);
                cmds("n; n; u; get egg");
                predict(|| cmd("d"));
                [room(), carry("jewel-encrusted egg")]
            });
            if seen != ["Up a Tree", true] || room() != "West of House" { throw seen; }
            if predict(|| walk("Living Room")) != () { throw "walked through a wall"; }
        "#;
        let plain = check(&game, &format!("{plan}{moves}"));
        assert_eq!(check(&game, &format!("{plan}{look}{moves}")), plain);
        assert_eq!(plain["commands"], 2);
        let caught = r#"try { walk("Living Room"); } catch {}"#;
        let thrown = error(
            &game,
            &format!(r#"{caught} predict(|| {{ throw "mistake" }});"#),
        );
        assert!(thrown.contains("mistake"), "{thrown}");
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn scripts_read_typed_state() {
        let row = check(
            &load("zork1"),
            r##"
            story("37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79");
            fn expect(what, holds) { if !holds { throw what; } }
            win("set=brass lantern,19");
            expect("start", in_room("West of House") && in_room("#" + peek(0)));
            expect("shut", !flag("small mailbox", 11) && within("leaflet", "small mailbox"));
            cmds("open mailbox; get leaflet");
            expect("open", flag("small mailbox", 11) && carry("leaflet"));
            expect("holder", holder("sword") == "Living Room" && holder("small mailbox") == room());
            walk("Behind House");
            cmd("open window");
            walk("Living Room", ["Attic"]);
            expect("lamp", here("brass lantern") && !flag("brass lantern", 19));
            expect("size", prop("sword", 15) == 30);
            expect("memory", byte(0) == 3 && word(word(12)) == peek(0) && word(0) == 256 * byte(0) + byte(1));
            bring("sword", "sword", "Kitchen");
            expect("brought", within("sword", "Kitchen"));
            at("Living Room", ["get lamp", || cmd("light lamp")]);
            expect("not ended", !ended() && won());
        "##,
        );
        let turns = row["turns"].as_array().unwrap();
        assert_eq!(turns.len() as u64, row["commands"].as_u64().unwrap() + 1);
        let taken = turns
            .iter()
            .find(|t| t["command"] == "get leaflet")
            .unwrap();
        let moved = taken["moved"].as_array().unwrap();
        assert!(moved.contains(&json!(["leaflet", "small mailbox", "cretin"])));
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn scripts_react_after_each_command() {
        let game = load("zork1");
        let row = check(
            &game,
            r#"
            win("in=leaflet:cretin");
            on("grab", || flag("small mailbox", 11) && !carry("leaflet"), || cmd("get leaflet"));
            on("noise", || true, || cmd("look"));
            off("noise");
            cmd("open mailbox");
        "#,
        );
        assert_eq!(row["commands"], 2);
        let lost = error(
            &game,
            r#"win("turns>=0"); lose(|| room() == "North of House"); cmds("n; s");"#,
        );
        assert!(lost.contains("lost"), "{lost}");
        let row = check(
            &game,
            r#"
            win("set=small mailbox,11");
            avoid(|| carry("leaflet"), ["wait"]);
            cmds("open mailbox; get leaflet");
        "#,
        );
        assert_eq!(row["commands"], 2 + DODGES);
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn helpers_wait_and_carry() {
        let row = check(
            &load("zork1"),
            r#"
            win("in=sword:Kitchen");
            win("in=brass lantern:Kitchen");
            wait_until(|| peek(2) == 3, "look");
            let quitting = "prompt=98e0";
            let leaves = predict(|| { wait_until(|| ended(), "quit", quitting); ended() });
            if leaves != true { throw "never said yes"; }
            cmd("quit");
            wait_until(|| true, "look", quitting);
            let answered = predict(|| { answer_yes(quitting); cmd("quit"); ended() });
            if answered != true { throw "nobody answered"; }
            when_lucky("n", || peek(2) >= 7, "examine house", "look");
            if room() != "North of House" { throw room(); }
            walk("Behind House");
            cmd("open window");
            let items = [["sword", "sword"], ["brass lantern", "lamp"]];
            fetch_all(items);
            let phrase = |word| `drop ${word}`;
            hand_over(items + [["leaflet", "leaflet"]], "Kitchen", phrase);
        "#,
        );
        let turns = row["turns"].as_array().unwrap();
        let count = |text: &str| turns.iter().filter(|t| t["command"] == text).count();
        assert_eq!((count("look"), count("examine house")), (5, 1));
        assert_eq!((count("no"), count("drop leaflet")), (1, 0));
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn walks_are_found_by_trying_directions() {
        let game = load("zork1");
        let row = check(
            &game,
            r#"
            win("in=cretin:Kitchen");
            player("cretin");
            walk("Behind House", ["North of House"]);
            if predict(|| walk("Kitchen")) != () { throw "walked through a window"; }
            cmd("open window");
            predict(|| player("brown sack"));
            walk("Living Room");
            walk("brown sack");
        "#,
        );
        let turns = row["turns"].as_array().unwrap();
        let rooms: Vec<_> = turns.iter().filter_map(|t| t["room"].as_str()).collect();
        assert!(rooms.contains(&"South of House") && !rooms.contains(&"North of House"));
        let lost = play(&game, r#"carry("sword");"#, 1, false, &Order::Declared).row;
        assert!(
            lost["error"]
                .as_str()
                .unwrap()
                .contains("declare the player's object")
        );
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn keys_and_timers_reach_the_story() {
        let load = |version| {
            let story = fs::read(format!("target/windows.z{version}")).unwrap();
            Game::new(&story).unwrap()
        };
        let row = check(
            &load(5),
            r#"
            win("global:0=5");
            if asks_key() { throw "a line is wanted"; }
            idle(2);
            if predict(|| { tick(); peek(0) }) != 3 || peek(0) != 2 { throw "time ran on"; }
            key("f1");
            cmd("key");
            if !asks_key() { throw "a key is wanted"; }
            keys("x");
            if peek(1) != 120 || asks_key() { throw peek(1); }
            idle(3);
        "#,
        );
        let turns = row["turns"].as_array().unwrap();
        assert!(turns[1]["status"].as_str().unwrap().contains("Ticks"));
        assert_eq!(turns[3]["command"], "<f1>");
        for (version, source, reason) in [
            (4, r#"key("up");"#, "wants a command"),
            (4, r#"cmds("key; look");"#, "wants a key"),
            (4, r#"key("hyper");"#, "unknown key"),
        ] {
            let error = error(&load(version), source);
            assert!(error.contains(reason), "{source}: {error}");
        }
        let untimed = error(&super::tests::load("zork1"), "tick();");
        assert!(untimed.contains("no timer"), "{untimed}");
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn broken_scripts_say_why() {
        let zork = load("zork1");
        for (source, reason) in [
            ("", "never called win"),
            ("cmd(", "Syntax error"),
            (r#"eval("1");"#, "eval"),
            (r#"import "x" as x;"#, "import"),
            (r#"story("0");"#, "another story"),
            (r#"carry("unicorn horn");"#, "unicorn horn"),
            (r#"holds("pc=1234");"#, "win or watch"),
            ("clock();", "shows no time"),
            ("peek(240);", "below 240"),
            ("byte(1 << 20);", "outside the story"),
            (r#"prop("sword", 1);"#, "no numeric property"),
            (r#"walk("Living Room");"#, "no open way"),
            (
                r#"must("get leaflet", || carry("leaflet"));"#,
                "get leaflet did not work",
            ),
            ("wait_until(|| false);", "gave up"),
            ("loop { predict(|| cmd(\"wait\")); }", "gave up"),
        ] {
            let error = error(&zork, source);
            assert!(error.contains(reason), "{source}: {error}");
        }
        let ended = error(&zork, r#"win("turns>=0"); cmds("quit; y; look");"#);
        assert!(ended.contains("story ended before \"look\""), "{ended}");
        assert_eq!(error(&zork, r#"win("in=sword:cretin");"#), "");
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn tasks_run_in_any_allowed_order() {
        let game = load("zork1");
        let plan = |after: &str| {
            format!(
                r#"
                player("cretin");
                win("in=leaflet:cretin");
                win("in=jewel-encrusted egg:cretin");
                task("read", [{after}], || {{ walk("West of House"); cmd("get leaflet"); }});
                task("open", [], || {{ walk("West of House"); cmd("open mailbox"); }});
                task("egg", [], || {{ walk("Up a Tree"); cmd("get egg"); }});
                solve();
                "#
            )
        };
        let good = plan(r#""open""#);
        let firsts: BTreeSet<_> = SEEDS
            .map(|seed| {
                let run = play(&game, &good, seed, true, &Order::Shuffled);
                assert!(run.passed, "{}", run.row["error"]);
                run.row["turns"][1]["task"].to_string()
            })
            .collect();
        assert_eq!(firsts, ["\"egg\"", "\"open\""].map(String::from).into());
        let loose = plan("");
        assert!(
            Vec::from_iter(SEEDS).into_iter().any(|s| !play(
                &game,
                &loose,
                s,
                false,
                &Order::Shuffled
            )
            .passed)
        );
        assert!(explain(&game, &good, 1..=4).is_ok());
        let extra = good.replace(r#"task("egg", []"#, r#"task("egg", ["open"]"#);
        assert!(play(&game, &extra, 1, false, &Order::Declared).passed);
        assert!(explain(&game, &extra, 1..=4).is_err());
        let fight = r#"
            let alive = || predict(|| {
                cmds("n; e; open window; w; w; get lamp; light lamp; get sword; move rug");
                cmds("open trapdoor; d; n; kill troll with sword; kill troll with sword");
                here("troll")
            });"#;
        let alive = |seed| {
            let source =
                format!("{fight} throw if alive.call() {{ \"alive\" }} else {{ \"gone\" }};");
            let run = play(&game, &source, seed, false, &Order::Declared);
            run.row["error"].as_str().unwrap().contains("alive")
        };
        let calm = SEEDS.into_iter().find(|&seed| !alive(seed)).unwrap();
        let wild = SEEDS.into_iter().find(|&seed| alive(seed)).unwrap();
        let rare =
            format!(r#"{fight} if alive.call() {{ task("late", ["egg"], || ()); }} solve();"#);
        let rare = good.replace("solve();", &rare);
        assert!(explain(&game, &rare, calm..=calm).is_ok());
        let both = calm.min(wild)..=calm.max(wild);
        assert!(
            explain(&game, &rare, both).is_err(),
            "other seeds declare more"
        );
        for (source, reason) in [
            (
                r#"win("turns>=0"); task("a", [], || ());"#,
                "never called solve",
            ),
            (r#"task("a", ["b"], || ()); solve();"#, "no task"),
            (r#"task("a", [], || solve()); solve();"#, "inside a task"),
        ] {
            let error = error(&game, source);
            assert!(error.contains(reason), "{source}: {error}");
        }
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn needs_are_met_before_they_become_due() {
        let game = load("zork1");
        let plan = |due: &str| {
            format!(
                r#"
                player("cretin");
                win("in=leaflet:cretin");
                win("in=jewel-encrusted egg:cretin");
                upkeep("post", || {due}, || {{ walk("West of House"); cmds("open mailbox; get leaflet"); }});
                task("look", [], || {{ would("n", || false); cmd("look"); }});
                task("egg", ["look"], || {{ walk("Up a Tree"); cmd("get egg"); }});
                solve();
                "#
            )
        };
        let good = plan(r#"in_room("Forest Path") && !carry("leaflet")"#);
        let run = play(&game, &good, 1, true, &Order::Declared);
        assert!(run.passed, "{}", run.row["error"]);
        let turns = run.row["turns"].as_array().unwrap();
        let mut order: Vec<_> = turns.iter().filter_map(|t| t["task"].as_str()).collect();
        order.dedup();
        assert_eq!(order, ["look", "post", "egg"]);
        let neglected = play(&game, &good, 1, false, &Order::Neglected("post".into()));
        assert!(!neglected.passed);
        let foreseen = plan(r#"in_room("North of House") && !carry("leaflet")"#);
        let run = play(&game, &foreseen, 1, true, &Order::Declared);
        assert_eq!(
            run.row["turns"][1]["task"], "look",
            "a guess is not the course"
        );
        let ahead = |late: &str| {
            let turns = format!(
                r#"
                player("cretin");
                win("in=jewel-encrusted egg:cretin");
                win("in=leaflet:cretin");
                upkeep("post", || in_room("Up a Tree") && !carry("leaflet"), || {{
                    if in_room("Forest Path") {{ throw "too far"; }}
                    walk("West of House");
                    cmds("open mailbox; get leaflet");
                }});
                task("stay", [], || cmd("look"));
                task("path", ["stay"], || walk("Forest Path"));
                task("egg", ["path"], || {{ {late} walk("Up a Tree"); cmd("get egg"); }});
                solve();
                "#
            );
            play(&game, &turns, 1, true, &Order::Declared)
        };
        let run = ahead("");
        assert!(run.passed, "{}", run.row["error"]);
        let turns = run.row["turns"].as_array().unwrap();
        let mut order: Vec<_> = turns.iter().filter_map(|t| t["task"].as_str()).collect();
        order.dedup();
        assert_eq!(
            order,
            ["stay", "post", "path", "egg"],
            "the last place that works"
        );
        let run = ahead(r#"throw "no egg";"#);
        assert_eq!(run.row["task"], "egg", "trouble belongs to its own task");
        let run = ahead(r#"while true { cmd("wait"); }"#);
        assert_eq!(run.row["task"], "egg", "an endless task ends where it is");
        let reason = run.row["error"].as_str().unwrap();
        assert!(reason.contains("after 3000 commands"), "{reason}");
        let hopeless = error(&game, &plan(r#"in_room("Forest Path")"#));
        assert!(
            hopeless.contains("post cannot wait until egg is done"),
            "{hopeless}"
        );
        let idle = good.replace("solve();", r#"upkeep("idle", || false, || ()); solve();"#);
        assert!(play(&game, &idle, 1, false, &Order::Declared).passed);
        assert!(explain(&game, &idle, 1..=1).is_err());
        let twice = r#"upkeep("a", || false, || ()); upkeep("a", || false, || ());"#;
        assert!(error(&game, twice).contains("two needs"));
    }
}

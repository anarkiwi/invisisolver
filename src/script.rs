//! Rhai scripts that read typed game state, predict commands and play a game.
use crate::{
    Vm,
    goal::{self, Test, View},
    ir::{Exit, Model},
    parent, relations,
};
use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, FnPtr, INT, NativeCallContext, Scope};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    fs,
    rc::Rc,
    sync::Arc,
};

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

/// What every seed shares.
struct Game {
    story: Vec<u8>,
    model: Arc<Model>,
    objects: u8,
    rooms: BTreeSet<u8>,
}

impl Game {
    fn read(story: &[u8]) -> Result<Self> {
        let model = Model::of(&goal::boot(story, 1), story)?;
        Ok(Self {
            story: story.to_vec(),
            objects: (crate::World::read(story)?.objects.len() / 9) as u8,
            rooms: model
                .exits
                .iter()
                .flat_map(|e| e.to.iter().copied().chain([e.room]))
                .collect(),
            model,
        })
    }
}

struct Player {
    game: Arc<Game>,
    vm: Vm,
    tests: HashMap<String, Rc<Test>>,
    ids: HashMap<String, u8>,
    watch: BTreeSet<usize>,
    goal: Vec<Rc<Test>>,
    lose: Option<FnPtr>,
    handlers: Vec<(String, FnPtr, FnPtr)>,
    handling: bool,
    /// A condition to keep out of, and commands that pass a turn instead.
    avoid: Option<(FnPtr, Array)>,
    /// Nesting of predictions, which leave no record.
    depth: usize,
    /// The game refused to go on, as opposed to an error in the script.
    stuck: bool,
    /// Commands typed, and commands run in all.
    acts: usize,
    steps: usize,
    text: String,
    visited: BTreeSet<usize>,
    ended: bool,
    turns: Vec<Value>,
}

impl Player {
    fn new(game: Arc<Game>, seed: u32) -> Self {
        Self {
            vm: goal::boot(&game.story, seed),
            game,
            tests: HashMap::new(),
            ids: HashMap::new(),
            watch: BTreeSet::new(),
            goal: vec![],
            lose: None,
            handlers: vec![],
            handling: false,
            avoid: None,
            depth: 0,
            stuck: false,
            acts: 0,
            steps: 0,
            text: String::new(),
            visited: BTreeSet::new(),
            ended: false,
            turns: vec![],
        }
    }

    fn test(&mut self, atom: &str) -> Result<Rc<Test>> {
        if let Some(test) = self.tests.get(atom) {
            return Ok(test.clone());
        }
        let test = Rc::new(Test::atom(atom, &self.game.story, &self.vm)?);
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

    fn id(&mut self, name: &str) -> Result<u8> {
        if let Some(&id) = self.ids.get(name) {
            return Ok(id);
        }
        let id = relations::resolve(name, &self.game.story, &self.vm, false)?;
        self.ids.insert(name.to_owned(), id);
        Ok(id)
    }

    fn name(&self, id: u8) -> String {
        match id {
            0 => String::new(),
            _ => self.vm.get_object_name(id.into()),
        }
    }

    fn global(&self, slot: INT) -> Result<INT> {
        ensure!((0..240).contains(&slot), "expected a global below 240");
        Ok(goal::global(self.vm.debug_memory(), slot as u8).into())
    }

    /// Minutes since midnight.
    fn clock(&self) -> Result<INT> {
        ensure!(
            self.game.story[1] & 2 != 0,
            "this story shows score, not time"
        );
        Ok(60 * self.global(1)? + self.global(2)?)
    }

    /// Run to the next prompt and record what the turn changed.
    fn advance(&mut self, command: Option<&str>) -> Result<()> {
        let before = (self.depth == 0).then(|| self.vm.debug_memory().to_vec());
        let rng = self.vm.options.rand_seed;
        self.steps += 1;
        ensure!(
            self.steps <= PREDICTIONS,
            "gave up after {PREDICTIONS} predicted commands"
        );
        if let Some(text) = command {
            ensure!(!self.ended, "story ended before {text:?}");
            ensure!(
                self.turns.len() <= COMMANDS,
                "gave up after {COMMANDS} commands"
            );
            let state = self.vm.prompt();
            self.vm.resume_prompt(&state);
            self.vm.handle_input(text.to_owned());
        }
        (self.text, self.visited, self.ended) = goal::step(&mut self.vm, &self.watch)?;
        let Some(before) = before else {
            return Ok(());
        };
        let after = self.vm.debug_memory();
        let (mut moved, mut flags) = (Vec::new(), Vec::new());
        for id in 1..=self.game.objects {
            let (old, new) = (parent(&before, id), parent(after, id));
            if old != new {
                moved.push(json!([self.name(id), self.name(old), self.name(new)]));
            }
            let at = crate::entry(after, id);
            let bits = |mem: &[u8]| u32::from_be_bytes(mem[at..at + 4].try_into().unwrap());
            let (old, new) = (bits(&before), bits(after));
            flags.extend(
                (0..32)
                    .filter(|bit| (old ^ new) << bit >> 31 != 0)
                    .map(|bit| json!([self.name(id), bit, new << bit >> 31])),
            );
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
            "command": command,
            "room": (!self.ended).then(|| self.vm.get_current_room().1),
            "moved": moved,
            "flags": flags,
            "globals": globals,
            "random": rng != self.vm.options.rand_seed,
            "prompt": format!("{:x}", self.vm.debug_pc()),
            "ended": self.ended,
            "text": self.text,
        }));
        Ok(())
    }

    fn here(&self) -> u8 {
        goal::global(self.vm.debug_memory(), 0) as u8
    }

    /// The first exit of a shortest walk whose doors and flags allow passage now.
    fn next(
        &self,
        to: u8,
        avoid: &BTreeSet<u8>,
        blocked: &BTreeSet<(u8, String)>,
    ) -> Option<String> {
        let mem = self.vm.debug_memory();
        let usable = |e: &&Exit| {
            !blocked.contains(&(e.room, e.word.clone()))
                && e.global.is_none_or(|slot| goal::global(mem, slot) != 0)
                && e.door.is_none_or(|id| {
                    self.game.model.open.len() != 1
                        || relations::Attribute {
                            id,
                            mask: self.game.model.open[0],
                            set: true,
                        }
                        .holds(mem)
                })
        };
        // Exits computed by a routine only help when the fixed ones do not connect.
        [1, usize::MAX].into_iter().find_map(|limit| {
            let mut first = BTreeMap::from([(self.here(), None)]);
            let mut queue = VecDeque::from([self.here()]);
            while let Some(room) = queue.pop_front() {
                if room == to {
                    return first[&room].map(str::to_owned);
                }
                let exits = self.game.model.exits.iter().filter(|e| e.room == room);
                for e in exits.filter(usable).filter(|e| !e.computed || limit > 1) {
                    for &dest in e.to.iter().filter(|d| !avoid.contains(d)) {
                        if !first.contains_key(&dest) {
                            first.insert(dest, first[&room].or(Some(e.word.as_str())));
                            queue.push_back(dest);
                        }
                    }
                }
            }
            None
        })
    }

    /// The room that holds an object now, or the room itself.
    fn place(&self, id: u8) -> Result<u8> {
        let mem = self.vm.debug_memory();
        std::iter::successors(Some(id), |&id| Some(parent(mem, id)).filter(|&p| p != 0))
            .take(self.game.objects.into())
            .find(|id| self.game.rooms.contains(id))
            .with_context(|| format!("{} is nowhere", self.vm.get_object_name(id.into())))
    }

    /// The next exit towards a target, or nothing on arrival.
    fn toward(
        &self,
        target: u8,
        avoid: &BTreeSet<u8>,
        blocked: &BTreeSet<(u8, String)>,
    ) -> Result<Option<String>> {
        let (room, to) = (self.here(), self.place(target)?);
        if room == to {
            return Ok(None);
        }
        let word = self.next(to, avoid, blocked).with_context(|| {
            format!("no open way from {} to {}", self.name(room), self.name(to))
        })?;
        Ok(Some(word))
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
    let (state, text, visited, handlers, lose, avoid, handling, goals) = {
        let mut now = player.borrow_mut();
        if now.ended {
            return Ok(Dynamic::UNIT);
        }
        now.depth += 1;
        (
            now.vm.prompt(),
            now.text.clone(),
            now.visited.clone(),
            now.handlers.clone(),
            now.lose.clone(),
            now.avoid.clone(),
            now.handling,
            now.goal.len(),
        )
    };
    let result = run();
    let mut now = player.borrow_mut();
    now.vm.resume_prompt(&state);
    (now.text, now.visited, now.ended) = (text, visited, false);
    (now.handlers, now.lose, now.avoid, now.handling) = (handlers, lose, avoid, handling);
    now.goal.truncate(goals);
    now.depth -= 1;
    // Running out of predictions ends the script instead.
    if std::mem::take(&mut now.stuck) && result.is_err() && now.steps <= PREDICTIONS {
        return Ok(Dynamic::UNIT);
    }
    result
}

/// Whether typing a command now leads straight to the condition.
fn leads(
    player: &Shared,
    context: &NativeCallContext,
    command: &str,
    condition: &FnPtr,
) -> Outcome<bool> {
    let answer = predict(player, || {
        let result = player.borrow_mut().advance(Some(command));
        halt(player, result)?;
        condition
            .call_within_context::<bool>(context, ())
            .map(Dynamic::from)
    })?;
    Ok(answer.as_bool().unwrap_or(true))
}

/// Type a command, passing turns first while it would lead somewhere to avoid.
fn turn(player: &Shared, context: &NativeCallContext, command: &str) -> Outcome<()> {
    let avoid = player
        .borrow()
        .avoid
        .clone()
        .filter(|_| !player.borrow().ended);
    if let Some((condition, options)) = avoid {
        for _ in 0..DODGES {
            if !leads(player, context, command, &condition)? {
                break;
            }
            let mut safe = None;
            for option in &options {
                let option = option.to_string();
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
    settle(player, context, command)
}

/// Type one command, then let the script react.
fn settle(player: &Shared, context: &NativeCallContext, command: &str) -> Outcome<()> {
    let result = player.borrow_mut().advance(Some(command));
    halt(player, result)?;
    player.borrow_mut().acts += 1;
    let lose = player.borrow().lose.clone();
    if let Some(lose) = lose
        && lose.call_within_context::<bool>(context, ())?
    {
        return halt(player, Err(anyhow::anyhow!("lost")));
    }
    if player.borrow().handling {
        return Ok(());
    }
    player.borrow_mut().handling = true;
    let handlers = player.borrow().handlers.clone();
    let result = handlers.iter().try_for_each(|(_, when, body)| {
        if !player.borrow().ended && when.call_within_context::<bool>(context, ())? {
            let _ = body.call_within_context::<Dynamic>(context, ())?;
        }
        Ok(())
    });
    player.borrow_mut().handling = false;
    result
}

fn walk(player: &Shared, context: &NativeCallContext, to: &str, avoid: &Array) -> Outcome<()> {
    let target = raise(player.borrow_mut().id(to))?;
    let avoid = avoid
        .iter()
        .map(|name| raise(player.borrow_mut().id(&name.to_string())))
        .collect::<Outcome<BTreeSet<_>>>()?;
    let mut blocked = BTreeSet::new();
    loop {
        let next = player.borrow().toward(target, &avoid, &blocked);
        let next = halt(player, next)?;
        let Some(word) = next else {
            return Ok(());
        };
        let (room, acts) = (player.borrow().here(), player.borrow().acts);
        turn(player, context, &word)?;
        let now = player.borrow();
        if now.acts > acts + 1 {
            blocked.clear();
        } else if now.here() == room {
            blocked.insert((room, word));
        }
    }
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
        |p, sha: &str| if sha == crate::hex(Sha256::digest(&p.game.story)) {
            Ok(())
        } else {
            Err(anyhow::anyhow!("script is for another story"))
        }
    );
    host!("win", |p, atom: &str| p
        .watch(atom)
        .map(|test| p.goal.push(test)));
    host!("watch", |p, atom: &str| p.watch(atom).map(drop));
    host!("holds", |p, atom: &str| p.holds(atom));
    host!("carry", |p, object: &str| p
        .holds(&format!("state=carry({object})")));
    host!("here", |p, object: &str| p
        .holds(&format!("state=here({object})")));
    host!("lit", |p, object: &str| p
        .holds(&format!("state=on({object})")));
    host!("opened", |p, object: &str| p
        .holds(&format!("state=open({object})")));
    host!("within", |p, object: &str, holder: &str| p
        .id(object)
        .and_then(|object| {
            let holder = p.id(holder)?;
            Ok(parent(p.vm.debug_memory(), object) == holder)
        }));
    host!("holder", |p, object: &str| p
        .id(object)
        .map(|id| { p.name(parent(p.vm.debug_memory(), id)) }));
    host!("room", |p| Ok::<_, anyhow::Error>(p.name(p.here())));
    host!("in_room", |p, room: &str| if room.starts_with('#') {
        p.id(room).map(|id| id == p.here())
    } else {
        p.holds(&format!("room={room}"))
    });
    host!("peek", |p, slot: INT| p.global(slot));
    host!("prop", |p, object: &str, number: INT| p
        .id(object)
        .and_then(|id| {
            goal::property(p.vm.debug_memory(), id, number.try_into()?)
                .map(INT::from)
                .with_context(|| format!("{object} has no numeric property {number}"))
        }));
    host!("clock", |p| p.clock());
    host!("ended", |p| Ok::<_, anyhow::Error>(p.ended));
    host!("lose", |p, when: FnPtr| {
        p.lose = Some(when);
        Ok::<_, anyhow::Error>(())
    });
    host!("on", |p, name: &str, when: FnPtr, body: FnPtr| {
        p.handlers.retain(|h| h.0 != name);
        p.handlers.push((name.to_owned(), when, body));
        Ok::<_, anyhow::Error>(())
    });
    host!("off", |p, name: &str| {
        p.handlers.retain(|h| h.0 != name);
        Ok::<_, anyhow::Error>(())
    });
    host!("avoid", |p, condition: FnPtr, options: Array| {
        p.avoid = Some((condition, options));
        Ok::<_, anyhow::Error>(())
    });
    host!("won", |p| Ok::<_, anyhow::Error>(
        p.goal.iter().all(|test| p.check(test))
    ));
    let shared = player.clone();
    engine.register_fn("predict", move |context: NativeCallContext, body: FnPtr| {
        predict(&shared, || {
            body.call_within_context::<Dynamic>(&context, ())
        })
    });
    let shared = player.clone();
    engine.register_fn("cmd", move |context: NativeCallContext, text: &str| {
        turn(&shared, &context, text)
    });
    let shared = player.clone();
    engine.register_fn("cmd", move |context: NativeCallContext, list: Array| {
        list.iter()
            .try_for_each(|text| turn(&shared, &context, &text.to_string()))
    });
    let shared = player.clone();
    engine.register_fn("walk", move |context: NativeCallContext, to: &str| {
        walk(&shared, &context, to, &Array::new())
    });
    let shared = player.clone();
    engine.register_fn(
        "walk",
        move |context: NativeCallContext, to: &str, avoid: Array| {
            walk(&shared, &context, to, &avoid)
        },
    );
    engine
}

fn play(game: &Arc<Game>, source: &str, seed: u32, trace: bool) -> (bool, Value) {
    let player = Rc::new(RefCell::new(Player::new(game.clone(), seed)));
    let engine = engine(&player);
    let result = (|| -> Outcome<()> {
        let library: AST = engine.compile(PRELUDE)?;
        let script = library.merge(&engine.compile(source)?);
        raise(player.borrow_mut().advance(None))?;
        engine.run_ast_with_scope(&mut Scope::new(), &script)
    })();
    let player = player.borrow();
    let error = match result {
        Err(error) => Some(error.to_string()),
        Ok(()) if player.goal.is_empty() => Some("the script never called win".to_owned()),
        Ok(()) => None,
    };
    let passed = error.is_none() && player.goal.iter().all(|test| player.check(test));
    let mut row = json!({
        "seed": seed,
        "passed": passed,
        "commands": player.turns.len().saturating_sub(1),
        "error": error,
    });
    if trace {
        row["turns"] = json!(player.turns);
    } else if !passed {
        row["last"] = json!(player.turns.last());
    }
    (passed, row)
}

/// Play a script for each seed. `--trace` includes every turn.
pub(crate) fn run(story: &[u8], args: &[String]) -> Result<()> {
    let (mut path, mut seeds, mut trace) = (None, 1..=1, false);
    for arg in args {
        if let Some(range) = arg.strip_prefix("--seeds=") {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            seeds = first.parse::<u32>()?..=last.parse()?;
        } else if arg == "--trace" {
            trace = true;
        } else if arg.starts_with("--") || path.replace(arg).is_some() {
            bail!("expected SCRIPT [--seeds=A-B] [--trace]");
        }
    }
    let source = fs::read_to_string(path.context("no script")?)?;
    let game = Arc::new(Game::read(story)?);
    let rows: Vec<_> = seeds
        .into_par_iter()
        .map(|seed| play(&game, &source, seed, trace))
        .collect();
    for (_, row) in &rows {
        println!("{row}");
    }
    let passed = rows.iter().filter(|r| r.0).count();
    eprintln!("passed {passed}/{}", rows.len());
    ensure!(passed == rows.len(), "script failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: std::ops::Range<u32> = 1..33;

    fn load(name: &str) -> Arc<Game> {
        Arc::new(Game::read(&fs::read(format!("target/{name}.z3")).unwrap()).unwrap())
    }

    fn error(game: &Arc<Game>, source: &str) -> String {
        let (passed, row) = play(game, source, 1, false);
        assert!(!passed, "{source}");
        row["error"].as_str().unwrap_or_default().to_owned()
    }

    fn check(game: &Arc<Game>, source: &str) -> Value {
        let (passed, row) = play(game, source, 1, true);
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
            SEEDS.filter(|&s| play(&game, &source, s, false).0).count()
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
        let plan = r#"win("state=carry(leaflet)");"#;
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
        let thrown = error(&game, r#"predict(|| { throw "mistake" });"#);
        assert!(thrown.contains("mistake"), "{thrown}");
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn scripts_read_typed_state() {
        let row = check(
            &load("zork1"),
            r##"
            story("37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79");
            fn must(what, holds) { if !holds { throw what; } }
            win("state=on(brass lantern)");
            must("start", in_room("West of House") && in_room("#" + peek(0)));
            must("shut", !opened("small mailbox") && within("leaflet", "small mailbox"));
            cmds("open mailbox; get leaflet");
            must("open", opened("small mailbox") && carry("leaflet"));
            must("holder", holder("sword") == "Living Room" && holder("small mailbox") == room());
            walk("Behind House");
            cmd("open window");
            walk("Living Room", ["Attic"]);
            must("lamp", here("brass lantern") && !lit("brass lantern"));
            must("size", prop("sword", 15) == 30);
            bring("sword", "sword", "Kitchen");
            must("brought", within("sword", "Kitchen"));
            at("Living Room", ["get lamp", || cmd("light lamp")]);
            must("not ended", !ended() && won());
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
            win("state=carry(leaflet)");
            on("grab", || opened("small mailbox") && !carry("leaflet"), || cmd("get leaflet"));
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
            win("state=open(small mailbox)");
            avoid(|| carry("leaflet"), ["wait"]);
            cmds("open mailbox; get leaflet");
        "#,
        );
        assert_eq!(row["commands"], 2 + DODGES);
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
            ("clock();", "score, not time"),
            ("peek(240);", "below 240"),
            (r#"prop("sword", 1);"#, "no numeric property"),
            (r#"walk("Living Room");"#, "no open way"),
            ("wait_until(|| false);", "gave up"),
            ("loop { predict(|| cmd(\"wait\")); }", "gave up"),
        ] {
            let error = error(&zork, source);
            assert!(error.contains(reason), "{source}: {error}");
        }
        let ended = error(&zork, r#"win("turns>=0"); cmds("quit; y; look");"#);
        assert!(ended.contains("story ended before \"look\""), "{ended}");
        assert_eq!(error(&zork, r#"win("state=carry(sword)");"#), "");
    }
}

//! A story in play on a machine of dezorkify, with the names that goals and scripts use.
use crate::objects;
use anyhow::{Context, Result, anyhow, bail, ensure};
use dezorkify::{Config, Input, Machine, Observer, Program, Snapshot, Stop, Story};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The most instructions of a turn.
pub(crate) const INSTRUCTIONS: u64 = 1_000_000;

/// What every machine of a story shares.
pub(crate) struct Game {
    pub program: Arc<Program>,
    names: Vec<String>,
    /// The shortest word for each direction.
    pub directions: Vec<String>,
}

impl Game {
    pub fn new(story: &[u8]) -> Result<Arc<Self>> {
        let story = Story::new(story.to_vec()).map_err(|e| anyhow!("{e}"))?;
        let version = story.layout().version;
        ensure!((3..=5).contains(&version), "expected a V3 to V5 story");
        let objects = story.objects().map_err(|e| anyhow!("{e}"))?;
        let mut directions = BTreeMap::<u8, String>::new();
        for word in story.dictionary().map_err(|e| anyhow!("{e}"))? {
            let [flags, values @ ..] = &word.data[..] else {
                continue;
            };
            let Some(&id) = values.get(usize::from(flags & 3 != 3)) else {
                continue;
            };
            if flags & 16 == 0 {
                continue;
            }
            let best = directions.entry(id).or_insert_with(|| word.text.clone());
            if (word.text.len(), &word.text) < (best.len(), best) {
                *best = word.text;
            }
        }
        Ok(Arc::new(Self {
            names: objects.into_iter().map(|o| o.name).collect(),
            directions: directions.into_values().rev().collect(),
            program: Program::new(story),
        }))
    }

    pub fn story(&self) -> &[u8] {
        self.program.story().bytes()
    }

    /// The number of objects.
    pub fn objects(&self) -> u16 {
        self.names.len() as u16
    }

    pub fn version(&self) -> u8 {
        self.story()[0]
    }

    pub fn config(seed: u32) -> Config {
        Config {
            seed,
            ..Config::default()
        }
    }
}

/// The watched instructions that a turn ran, and whether it drew a random number.
struct Watch<'a> {
    watch: &'a BTreeSet<usize>,
    visited: BTreeSet<usize>,
    random: bool,
}

impl Observer for Watch<'_> {
    const STEPS: bool = true;
    const FLOW: bool = true;

    fn step(&mut self, _: &Machine, pc: u32) -> bool {
        if self.watch.contains(&(pc as usize)) {
            self.visited.insert(pc as usize);
        }
        true
    }

    fn random(&mut self, _: u32, _: i16, _: u16) {
        self.random = true;
    }
}

/// What a story did until it stopped.
#[derive(Clone, Default)]
pub(crate) struct Turn {
    pub text: String,
    pub visited: BTreeSet<usize>,
    pub random: bool,
    pub ended: bool,
}

/// Net changes over a whole turn, including autonomous events.
#[derive(serde::Serialize)]
pub(crate) struct Delta {
    pub moves: BTreeMap<u16, u16>,
    pub flags: Vec<(u16, (u8, bool))>,
    pub globals: BTreeMap<u8, i16>,
}
impl Delta {
    pub fn between(old: &[u8], mem: &[u8], objects: u16) -> Self {
        let globals = (0..240)
            .filter_map(|i| {
                let n = crate::goal::global(mem, i);
                (crate::goal::global(old, i) != n).then_some((i, n))
            })
            .collect();
        let moves = (1..=objects)
            .filter_map(|i| {
                let n = objects::parent(mem, i);
                (objects::parent(old, i) != n).then_some((i, n))
            })
            .collect();
        let flags = (1..=objects)
            .flat_map(|i| objects::flipped(old, mem, i).map(move |f| (i, f)))
            .collect();
        Self {
            moves,
            flags,
            globals,
        }
    }
}

/// A machine with what it waits for.
pub(crate) struct Vm {
    pub game: Arc<Game>,
    machine: Machine,
    stop: Stop,
    status: Arc<str>,
}

/// A machine at a stop.
#[derive(Clone)]
pub(crate) struct State {
    snapshot: Snapshot,
    stop: Stop,
    status: Arc<str>,
}

impl State {
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
}

impl Vm {
    /// A machine before its first instruction.
    pub fn new(game: &Arc<Game>, seed: u32) -> Self {
        Self {
            machine: Machine::new(game.program.clone(), Game::config(seed)),
            game: game.clone(),
            stop: Stop::Budget,
            status: "".into(),
        }
    }

    /// Dynamic and static memory.
    pub fn memory(&self) -> &[u8] {
        self.machine.memory()
    }

    /// The address of the next instruction, or of the one that waits for input.
    pub fn pc(&self) -> usize {
        self.machine.pc() as usize
    }

    /// The short name of an object.
    pub fn name(&self, id: u16) -> String {
        let name = usize::from(id)
            .checked_sub(1)
            .and_then(|n| self.game.names.get(n));
        name.cloned().unwrap_or_default()
    }

    /// The name of the room in the first global, which the status line of a V3 story shows.
    pub fn room(&self) -> String {
        self.name(self.machine.global(16))
    }

    /// The upper window.
    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn asks_key(&self) -> bool {
        matches!(self.stop, Stop::Key { .. })
    }

    pub fn state(&mut self) -> State {
        State {
            snapshot: self.machine.snapshot(),
            stop: self.stop,
            status: self.status.clone(),
        }
    }

    pub fn restore(&mut self, state: &State) {
        self.machine
            .restore(&state.snapshot)
            .expect("a state of this story");
        (self.stop, self.status) = (state.stop, state.status.clone());
    }

    /// Type a line, cut to the room that the story has for it.
    pub fn line(&mut self, text: &str) -> Result<()> {
        let room = match self.stop {
            Stop::Line { room, .. } => room,
            Stop::Key { .. } => bail!("the story wants a key, not {text:?}"),
            _ => bail!("the story ended before {text:?}"),
        };
        let text = text.chars().take(room.into()).collect();
        self.give(&Input::Line(text))
    }

    /// Press a key, which ends the line where the story waits for one.
    pub fn key(&mut self, name: &str, code: u8) -> Result<()> {
        let input = match self.stop {
            Stop::Key { .. } => Input::Key(code),
            _ => Input::Ended(String::new(), code),
        };
        self.give(&input)
            .with_context(|| format!("the story wants a command, not the key {name}"))
    }

    /// Let the timer of the prompt run out.
    pub fn tick(&mut self) -> Result<()> {
        self.give(&Input::Timeout)
            .context("the prompt has no timer")
    }

    fn give(&mut self, input: &Input) -> Result<()> {
        self.machine.give(input).map_err(|e| anyhow!("{e:?}"))
    }

    /// Run until the story waits or ends.
    pub fn run(&mut self, watch: &BTreeSet<usize>) -> Result<Turn> {
        self.observed(watch, ()).map(|(turn, ())| turn)
    }

    pub fn observed<O: Observer>(
        &mut self,
        watch: &BTreeSet<usize>,
        observer: O,
    ) -> Result<(Turn, O)> {
        let seen = Watch {
            watch,
            visited: BTreeSet::new(),
            random: false,
        };
        let mut observers = (seen, observer);
        self.stop = self.machine.run(&mut observers, INSTRUCTIONS);
        let (seen, observer) = observers;
        let output = self.machine.take_output();
        self.status = output.upper.join("\n").into();
        let ended = match self.stop {
            Stop::Line { .. } | Stop::Key { .. } => false,
            Stop::Quit => true,
            Stop::Fault(fault) => bail!("{fault}"),
            Stop::Budget | Stop::Observer => bail!("instruction budget exceeded"),
        };
        Ok((
            Turn {
                text: output.text,
                visited: seen.visited,
                random: seen.random,
                ended,
            },
            observer,
        ))
    }
}

//! Forward playback of structured solutions that react to typed game state.
use crate::{
    Vm,
    goal::{self, Expr, Test, View},
    ir::{Exit, Model},
    parent, relations,
};
use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
};

const TRAVEL: usize = 150;

fn limit() -> usize {
    50
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Step {
    Command(String),
    Until {
        until: Expr,
        #[serde(default = "limit")]
        max: usize,
        #[serde(rename = "do")]
        body: Vec<Step>,
    },
    If {
        #[serde(rename = "if")]
        test: Expr,
        then: Vec<Step>,
        #[serde(default, rename = "else")]
        other: Vec<Step>,
    },
    Expect {
        expect: Expr,
    },
    On {
        on: String,
        when: Expr,
        #[serde(rename = "do")]
        body: Vec<Step>,
    },
    Off {
        off: String,
    },
    Goto {
        goto: String,
        #[serde(default)]
        avoid: Vec<String>,
    },
    At {
        at: String,
        #[serde(rename = "do")]
        body: Vec<Step>,
    },
    Let {
        #[serde(rename = "let")]
        name: String,
        global: u8,
        #[serde(default)]
        map: BTreeMap<String, String>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    story_sha256: Option<String>,
    /// Conditions that steps refer to as @NAME.
    #[serde(default)]
    names: BTreeMap<String, Expr>,
    goal: Expr,
    /// Abandon the run as soon as this holds.
    never: Option<Expr>,
    steps: Vec<Step>,
}

enum Op {
    Command(String),
    Until(Test, usize, Vec<Op>),
    If(Test, Vec<Op>, Vec<Op>),
    Expect(Test),
    On(String, Test, Vec<Op>),
    Off(String),
    Goto(u8, BTreeSet<u8>),
    At(u8, Vec<Op>),
    Let(String, u8, BTreeMap<String, String>),
}

fn compile(
    steps: &[Step],
    names: &BTreeMap<String, Expr>,
    story: &[u8],
    vm: &Vm,
) -> Result<Vec<Op>> {
    let test = |e: &Expr| Test::parse(&e.expand(names)?, story, vm);
    let block = |s| compile(s, names, story, vm);
    let room = |name: &String| relations::resolve(name, story, vm, false);
    let compiled = steps.iter().map(|step| {
        Ok(match step {
            Step::Command(text) => Op::Command(text.clone()),
            Step::Until { until, max, body } => Op::Until(test(until)?, *max, block(body)?),
            Step::If {
                test: when,
                then,
                other,
            } => Op::If(test(when)?, block(then)?, block(other)?),
            Step::Expect { expect } => Op::Expect(test(expect)?),
            Step::On { on, when, body } => Op::On(on.clone(), test(when)?, block(body)?),
            Step::Off { off } => Op::Off(off.clone()),
            Step::Goto { goto, avoid } => {
                Op::Goto(room(goto)?, avoid.iter().map(room).collect::<Result<_>>()?)
            }
            Step::At { at, body } => Op::At(room(at)?, block(body)?),
            Step::Let { name, global, map } => {
                ensure!(*global < 240, "expected a global below 240");
                Op::Let(name.clone(), *global, map.clone())
            }
        })
    });
    compiled.collect()
}

impl Op {
    fn addresses(&self, watch: &mut BTreeSet<usize>) {
        let (test, bodies): (_, [&[Self]; 2]) = match self {
            Self::At(_, body) => return body.iter().for_each(|op| op.addresses(watch)),
            Self::Until(test, _, body) | Self::On(_, test, body) => (test, [body, &[]]),
            Self::If(test, then, other) => (test, [then, other]),
            Self::Expect(test) => (test, [&[], &[]]),
            _ => return,
        };
        test.addresses(watch);
        bodies
            .into_iter()
            .flatten()
            .for_each(|op| op.addresses(watch));
    }
}

struct Player<'a> {
    model: &'a Model,
    never: Option<&'a Test>,
    vm: Vm,
    objects: u8,
    rooms: &'a BTreeSet<u8>,
    watch: BTreeSet<usize>,
    handlers: Vec<(&'a str, &'a Test, &'a [Op])>,
    handling: bool,
    vars: BTreeMap<&'a str, String>,
    text: String,
    visited: BTreeSet<usize>,
    ended: bool,
    turns: Vec<Value>,
}

impl<'a> Player<'a> {
    fn holds(&self, test: &Test) -> bool {
        test.holds(&View {
            vm: &self.vm,
            text: &self.text,
            visited: &self.visited,
            ended: self.ended,
        })
    }

    fn render(&self, template: &str) -> Result<String> {
        let mut out = template.to_owned();
        for (name, value) in &self.vars {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        ensure!(!out.contains('{'), "unbound variable in {template:?}");
        Ok(out)
    }

    /// Run to the next prompt and record what the turn changed.
    fn advance(&mut self, command: Option<String>) -> Result<()> {
        let before = self.vm.debug_memory().to_vec();
        let rng = self.vm.options.rand_seed;
        if let Some(text) = &command {
            ensure!(!self.ended, "story ended before {text:?}");
            let state = self.vm.prompt();
            self.vm.resume_prompt(&state);
            self.vm.handle_input(text.clone());
        }
        (self.text, self.visited, self.ended) = goal::step(&mut self.vm, &self.watch)?;
        let name = |id: u8| match id {
            0 => String::new(),
            _ => self.vm.get_object_name(id.into()),
        };
        let after = self.vm.debug_memory();
        let (mut moved, mut flags) = (Vec::new(), Vec::new());
        for id in 1..=self.objects {
            let (old, new) = (parent(&before, id), parent(after, id));
            if old != new {
                moved.push(json!([name(id), name(old), name(new)]));
            }
            let at = crate::entry(after, id);
            let bits = |mem: &[u8]| u32::from_be_bytes(mem[at..at + 4].try_into().unwrap());
            let (old, new) = (bits(&before), bits(after));
            flags.extend(
                (0..32)
                    .filter(|bit| (old ^ new) << bit >> 31 != 0)
                    .map(|bit| json!([name(id), bit, new << bit >> 31])),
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
        if let Some(test) = self.never {
            ensure!(!self.holds(test), "never {}", test.label());
        }
        Ok(())
    }

    fn react(&mut self) -> Result<()> {
        if self.handling {
            return Ok(());
        }
        self.handling = true;
        for (name, test, body) in self.handlers.clone() {
            if !self.ended && self.holds(test) {
                self.run(body).with_context(|| format!("handler {name}"))?;
            }
        }
        self.handling = false;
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
        blocked: &BTreeSet<(u8, &str)>,
    ) -> Option<&'a str> {
        let mem = self.vm.debug_memory();
        let usable = |e: &&Exit| {
            !blocked.contains(&(e.room, e.word.as_str()))
                && e.global.is_none_or(|slot| goal::global(mem, slot) != 0)
                && e.door.is_none_or(|id| {
                    self.model.open.len() != 1
                        || relations::Attribute {
                            id,
                            mask: self.model.open[0],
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
                    return first[&room];
                }
                let exits = self.model.exits.iter().filter(|e| e.room == room);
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
            .take(self.objects.into())
            .find(|id| self.rooms.contains(id))
            .with_context(|| format!("{} is nowhere", self.vm.get_object_name(id.into())))
    }

    fn travel(&mut self, target: u8, avoid: &BTreeSet<u8>) -> Result<()> {
        let mut blocked = BTreeSet::new();
        for _ in 0..TRAVEL {
            let (room, to) = (self.here(), self.place(target)?);
            if room == to {
                return Ok(());
            }
            let word = self.next(to, avoid, &blocked).with_context(|| {
                let name = |id: u8| self.vm.get_object_name(id.into());
                format!("no open way from {} to {}", name(room), name(to))
            })?;
            self.advance(Some(word.to_owned()))?;
            if self.here() == room {
                blocked.insert((room, word));
            }
            let turns = self.turns.len();
            self.react()?;
            if self.turns.len() > turns {
                blocked.clear();
            }
        }
        bail!("still travelling after {TRAVEL} moves")
    }

    fn run(&mut self, ops: &'a [Op]) -> Result<()> {
        for (index, op) in ops.iter().enumerate() {
            self.apply(op).with_context(|| format!("step {index}"))?;
        }
        Ok(())
    }

    fn apply(&mut self, op: &'a Op) -> Result<()> {
        match op {
            Op::Command(text) => {
                self.advance(Some(self.render(text)?))?;
                self.react()?;
            }
            Op::Until(test, max, body) => {
                let mut left = *max;
                while !self.holds(test) {
                    ensure!(left > 0, "no {} after {max} rounds", test.label());
                    left -= 1;
                    self.run(body)?;
                }
            }
            Op::If(test, then, other) => {
                self.run(if self.holds(test) { then } else { other })?;
            }
            Op::Expect(test) => ensure!(self.holds(test), "expected {}", test.label()),
            Op::On(name, test, body) => {
                self.handlers.retain(|h| h.0 != name);
                self.handlers.push((name, test, body));
            }
            Op::Goto(to, avoid) => self.travel(*to, avoid)?,
            Op::At(room, body) => {
                for op in body {
                    self.travel(*room, &BTreeSet::new())?;
                    self.apply(op)?;
                }
            }
            Op::Off(name) => self.handlers.retain(|h| h.0 != name),
            Op::Let(name, slot, map) => {
                let value = goal::global(self.vm.debug_memory(), *slot).to_string();
                let value = if map.is_empty() {
                    value
                } else {
                    map.get(&value)
                        .with_context(|| format!("no mapping for {name}={value}"))?
                        .clone()
                };
                self.vars.insert(name, value);
            }
        }
        Ok(())
    }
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
    let script: Script = serde_json::from_str(&fs::read_to_string(path.context("no script")?)?)?;
    if let Some(expected) = &script.story_sha256 {
        ensure!(
            *expected == crate::hex(Sha256::digest(story)),
            "script is for another story"
        );
    }
    let vm = goal::boot(story, 1);
    let ops = compile(&script.steps, &script.names, story, &vm)?;
    let test = |e: &Expr| Test::parse(&e.expand(&script.names)?, story, &vm);
    let won = test(&script.goal)?;
    let never = script.never.as_ref().map(test).transpose()?;
    let model = Model::of(&vm, story)?;
    let objects = (crate::World::read(story)?.objects.len() / 9) as u8;
    let rooms = model
        .exits
        .iter()
        .flat_map(|e| e.to.iter().copied().chain([e.room]))
        .collect();
    let mut watch = BTreeSet::new();
    for test in never.iter().chain([&won]) {
        test.addresses(&mut watch);
    }
    ops.iter().for_each(|op| op.addresses(&mut watch));
    let rows: Vec<_> = seeds
        .into_par_iter()
        .map(|seed| {
            let mut player = Player {
                model: &model,
                never: never.as_ref(),
                vm: goal::boot(story, seed),
                objects,
                rooms: &rooms,
                watch: watch.clone(),
                handlers: vec![],
                handling: false,
                vars: BTreeMap::new(),
                text: String::new(),
                visited: BTreeSet::new(),
                ended: false,
                turns: vec![],
            };
            let result = player.advance(None).and_then(|()| player.run(&ops));
            let passed = result.is_ok() && player.holds(&won);
            let mut row = json!({
                "seed": seed,
                "passed": passed,
                "commands": player.turns.len().saturating_sub(1),
                "error": result.err().map(|e| format!("{e:#}")),
            });
            if trace {
                row["turns"] = json!(player.turns);
            } else if !passed {
                row["last"] = json!(player.turns.last());
            }
            (passed, row)
        })
        .collect();
    for (_, row) in &rows {
        println!("{row}");
    }
    let passed = rows.iter().filter(|r| r.0).count();
    eprintln!("passed {passed}/{}", rows.len());
    ensure!(passed == rows.len(), "script failed");
    Ok(())
}

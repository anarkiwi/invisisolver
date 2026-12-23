//! Finite control flow over concrete, seeded prompts.
use super::Game;
use crate::{
    entry,
    oracle::fixtures::{capture, render},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

type Block = Vec<Op>;
type Table = BTreeMap<u16, String>;
pub(super) type Program = BTreeMap<String, Block>;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Expr {
    Literal(usize),
    Read(Read),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Read {
    Turn,
    Room,
    Score,
    Global(u8),
    Parent(u8),
    Var(String),
    Word(Box<Expr>, u16),
    Add(Box<Expr>, usize),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Test {
    Won,
    Ended,
    Text(String),
    Attribute(u8, u8),
    Eq(Expr, Expr),
    Ne(Expr, Expr),
    Lt(Expr, Expr),
    Le(Expr, Expr),
    In(Expr, Vec<usize>),
    Parents(Vec<u8>, Expr),
    Not(Box<Test>),
    All(Vec<Test>),
    Any(Vec<Test>),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Op {
    Call(String),
    Mark(String),
    Command(String),
    Route(usize, usize),
    Guarded(usize, usize, Test),
    Capture(String, String),
    Bind(String, Expr),
    Label(String, Expr, Table),
    Lookup(Expr, Table),
    Require(Test, String),
    If(Test, Block, Block),
    Until(Test, usize, Block),
    Repeat(Expr, usize, Block),
    Retry(usize, Block, Block),
    Choose(Vec<Block>),
}

#[derive(Default, Serialize)]
pub(super) struct Stats {
    routines: usize,
    instructions: usize,
    order_edges: usize,
    predicates: usize,
    binding_sites: usize,
    command_sites: usize,
    lookup_entries: usize,
    guide_commands: usize,
    retained_commands: usize,
    retry_sites: usize,
    pub(super) rollbacks: usize,
}

impl Test {
    fn atoms(&self) -> usize {
        match self {
            Self::Not(t) => t.atoms(),
            Self::Any(ts) | Self::All(ts) => ts.iter().map(Self::atoms).sum(),
            Self::Parents(ids, _) => ids.len(),
            _ => 1,
        }
    }
}

impl Stats {
    pub(super) fn check(program: &Program, len: usize) -> Result<Self> {
        let mut stats = Self {
            routines: program.len(),
            guide_commands: len,
            ..Self::default()
        };
        let mut retained = vec![false; len];
        let mut seen = HashSet::new();
        let mut stack = HashSet::new();
        stats.visit(program, "main", &mut retained, &mut seen, &mut stack)?;
        ensure!(seen.len() == program.len(), "unreachable plan routine");
        stats.retained_commands = retained.into_iter().filter(|&x| x).count();
        Ok(stats)
    }

    fn visit<'a>(
        &mut self,
        p: &'a Program,
        name: &'a str,
        used: &mut [bool],
        seen: &mut HashSet<&'a str>,
        active: &mut HashSet<&'a str>,
    ) -> Result<()> {
        ensure!(!active.contains(name), "recursive call to {name}");
        if !seen.insert(name) {
            return Ok(());
        }
        active.insert(name);
        let mut todo = vec![
            p.get(name)
                .with_context(|| format!("unknown routine {name}"))?,
        ];
        while let Some(block) = todo.pop() {
            self.instructions += block.len();
            self.order_edges += block.len().saturating_sub(1);
            for op in block {
                use Op::*;
                match op {
                    Route(a, b) | Guarded(a, b, _) => {
                        ensure!(a < b && *b <= used.len(), "invalid route [{a},{b})");
                        used[*a..*b].fill(true);
                        if let Guarded(_, _, t) = op {
                            self.predicates += t.atoms();
                        }
                    }
                    Call(c) => self.visit(p, c, used, seen, active)?,
                    Mark(_) => {}
                    Bind(..) | Capture(..) => self.binding_sites += 1,
                    Label(_, _, map) => {
                        self.lookup_entries += map.len();
                        self.binding_sites += 1;
                    }
                    Lookup(_, map) => {
                        self.lookup_entries += map.len();
                        self.command_sites += 1;
                    }
                    Command(_) => self.command_sites += 1,
                    Require(t, _) => self.predicates += t.atoms(),
                    If(t, a, b) => {
                        self.predicates += t.atoms();
                        todo.extend([a, b]);
                    }
                    Until(t, _, b) => {
                        self.predicates += t.atoms();
                        todo.push(b);
                    }
                    Repeat(_, _, b) => todo.push(b),
                    Retry(n, a, b) => {
                        ensure!(*n > 0, "empty retry");
                        self.retry_sites += 1;
                        todo.extend([a, b]);
                    }
                    Choose(bs) => {
                        ensure!(!bs.is_empty(), "empty choice");
                        todo.extend(bs);
                    }
                }
            }
        }
        active.remove(name);
        Ok(())
    }
}

#[derive(Clone, Default)]
pub(super) struct Bindings<'a> {
    numbers: HashMap<&'a str, usize>,
    strings: HashMap<&'a str, String>,
    pub(super) labels: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) milestones: Vec<(&'a str, usize)>,
}

#[derive(Debug)]
struct Rejected(String);
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

pub(super) struct Runner<'a> {
    pub(super) game: Game,
    pub(super) program: &'a Program,
    pub(super) guide: &'a [String],
    pub(super) stats: Stats,
    pub(super) env: Bindings<'a>,
}

impl<'a> Runner<'a> {
    fn value(&self, e: &Expr) -> Result<usize> {
        let read = match e {
            Expr::Literal(n) => return Ok(*n),
            Expr::Read(r) => r,
        };
        let g = &self.game;
        Ok(match read {
            Read::Turn => g.commands.len(),
            Read::Room => g.room().into(),
            Read::Score => g.global(1).into(),
            Read::Global(slot) => {
                ensure!(*slot < 240, "invalid global");
                g.global(*slot as usize).into()
            }
            Read::Parent(id) => {
                ensure!(*id != 0, "object zero");
                g.parent(*id).into()
            }
            Read::Var(k) => *self
                .env
                .numbers
                .get(k.as_str())
                .with_context(|| format!("unbound {k}"))?,
            Read::Word(base, i) => {
                let at = self
                    .value(base)?
                    .checked_add(2 * usize::from(*i))
                    .context("address overflow")?;
                let bytes =
                    g.vm.debug_memory()
                        .get(at..)
                        .and_then(|b| b.get(..2))
                        .context("invalid word address")?;
                u16::from_be_bytes([bytes[0], bytes[1]]).into()
            }
            Read::Add(x, n) => self
                .value(x)?
                .checked_add(*n)
                .context("addition overflow")?,
        })
    }

    fn test(&self, t: &Test) -> Result<bool> {
        let g = &self.game;
        Ok(match t {
            Test::Won => g.hit,
            Test::Ended => g.ended,
            Test::Text(s) => g.text.contains(s),
            Test::Attribute(id, bit) => {
                ensure!(*id > 0 && *bit < 32, "invalid V3 attribute");
                let m = g.vm.debug_memory();
                m[entry(m, *id) + usize::from(bit / 8)] & (128 >> (bit % 8)) != 0
            }
            Test::Eq(x, y) => self.value(x)? == self.value(y)?,
            Test::Ne(x, y) => self.value(x)? != self.value(y)?,
            Test::Lt(x, y) => self.value(x)? < self.value(y)?,
            Test::Le(x, y) => self.value(x)? <= self.value(y)?,
            Test::In(x, vs) => vs.contains(&self.value(x)?),
            Test::Parents(ids, x) => {
                ensure!(!ids.contains(&0), "object zero");
                let dest = self.value(x)?;
                ids.iter().all(|i| usize::from(g.parent(*i)) == dest)
            }
            Test::Not(t) => !self.test(t)?,
            Test::All(ts) | Test::Any(ts) => {
                let all = matches!(t, Test::All(_));
                for t in ts {
                    if self.test(t)? != all {
                        return Ok(!all);
                    }
                }
                all
            }
        })
    }

    fn lookup(&self, expr: &Expr, table: &'a Table) -> Result<&'a str> {
        let n = self.value(expr)?;
        table
            .get(&u16::try_from(n)?)
            .map(String::as_str)
            .ok_or_else(|| Rejected(format!("unmapped value {n}")).into())
    }

    fn issue(&mut self, cmd: &str) -> Result<()> {
        let input = render(cmd, &self.env.strings)?;
        ensure!(
            !input.is_empty() && !input.contains(['\r', '\n']),
            "invalid command"
        );
        self.game
            .step(&input)
            .with_context(|| Rejected(format!("command failed: {input}")))?;
        Ok(())
    }

    fn attempt(&mut self, body: &'a Block) -> Result<()> {
        let save = self.game.checkpoint();
        let env = self.env.clone();
        if let Err(error) = self.execute(body) {
            self.game.restore(save);
            self.env = env;
            self.stats.rollbacks += 1;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn execute(&mut self, block: &'a Block) -> Result<()> {
        for op in block {
            use Op::*;
            match op {
                Call(name) => self
                    .execute(&self.program[name])
                    .with_context(|| format!("in {name}"))?,
                Mark(name) => self.env.milestones.push((name, self.game.commands.len())),
                Command(cmd) => self.issue(cmd)?,
                Route(start, end) | Guarded(start, end, _) => {
                    for index in *start..*end {
                        let cmd = &self.guide[index];
                        let room = self.game.room();
                        self.issue(cmd)?;
                        self.game.guide_steps.push((
                            self.game.commands.len() - 1,
                            index,
                            room,
                            self.game.room(),
                        ));
                        if let Guarded(_, _, t) = op
                            && !self.test(t)?
                        {
                            bail!(Rejected(format!("guard failed after {cmd}")))
                        }
                    }
                }
                Capture(name, pattern) => {
                    self.env
                        .strings
                        .insert(name, capture(&self.game.text, pattern)?);
                }
                Bind(name, x) => {
                    self.env.numbers.insert(name, self.value(x)?);
                }
                Label(name, x, table) => {
                    let s = self.lookup(x, table)?;
                    self.env.strings.insert(name, s.to_owned());
                    self.env.labels.entry(name).or_default().push(s);
                }
                Lookup(x, table) => self.issue(self.lookup(x, table)?)?,
                Require(t, msg) => {
                    if !self.test(t)? {
                        bail!(Rejected(msg.clone()))
                    }
                }
                If(t, a, b) => self.execute(if self.test(t)? { a } else { b })?,
                Until(t, max, body) => {
                    let mut left = *max;
                    while !self.test(t)? {
                        if left == 0 {
                            bail!(Rejected("event limit exhausted".into()))
                        }
                        self.execute(body)?;
                        left -= 1;
                    }
                }
                Repeat(x, max, body) => {
                    for _ in 0..self.value(x)?.min(*max) {
                        self.execute(body)?;
                    }
                }
                Retry(n, body, delay) => {
                    for i in 0..*n {
                        match self.attempt(body) {
                            Ok(()) => break,
                            Err(e) if e.is::<Rejected>() && i + 1 < *n => self.execute(delay)?,
                            Err(e) => return Err(e),
                        }
                    }
                }
                Choose(options) => {
                    for (i, body) in options.iter().enumerate() {
                        match self.attempt(body) {
                            Ok(()) => break,
                            Err(e) if e.is::<Rejected>() && i + 1 < options.len() => (),
                            Err(e) => return Err(e),
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

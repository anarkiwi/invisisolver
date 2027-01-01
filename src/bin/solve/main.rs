//! Compile observed VM turns into a bounded symbolic planning problem.
mod backward;
#[cfg(test)]
mod backward_tests;
mod grammar;
mod plan;
#[cfg(test)]
mod tests;
use clap::Parser;
use dezorkify::{Config, Input, Machine, Observer, Program, Snapshot, Stop, Story};
use indicatif::{ProgressBar, ProgressStyle};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    error::Error,
    fs,
    path::PathBuf,
    sync::Arc,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[derive(Parser)]
struct Options {
    story: PathBuf,
    ir: PathBuf,
    /// Prefer states exposing new call edges in a saturation report.
    #[arg(long)]
    coverage: Option<PathBuf>,
    /// Minimum signed V3 status score.
    #[arg(long)]
    score: i16,
    /// Trace prerequisites for an exact score assignment and emit JSON.
    #[arg(long, conflicts_with_all=["turns","states","query"])]
    backward: bool,
    /// Maximum commands in the model.
    #[arg(long, default_value_t = 0)]
    turns: usize,
    /// Maximum prompt states to expand. Omit for worklist exhaustion.
    #[arg(long)]
    states: Option<usize>,
    /// Write the standalone SMT-LIB query.
    #[arg(long, required_unless_present = "backward")]
    query: Option<PathBuf>,
    #[arg(long, default_value_t = 1_000_000)]
    budget: u64,
    #[arg(long, default_value_t = 1)]
    seed: u32,
}
#[derive(Default)]
struct Reads {
    cells: Vec<bool>,
    calls: Vec<(u32, u32)>,
    reset: bool,
}
#[derive(serde::Deserialize)]
struct Coverage {
    sha256: String,
    edges: BTreeSet<(u32, u32)>,
}
impl Observer for Reads {
    const FLOW: bool = true;
    fn call(&mut self, pc: u32, target: u32, _: &[u16]) {
        self.calls.push((pc, target));
    }
    fn reset(&mut self, _: u32) {
        self.reset = true;
    }
    const MEMORY: bool = true;
    fn read(&mut self, _: u32, at: u32, n: u8, _: u16) {
        for i in at as usize..at as usize + n as usize {
            if let Some(b) = self.cells.get_mut(i) {
                *b = true;
            }
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Rule {
    guard: Vec<(usize, u8)>,
    writes: Vec<(usize, u8)>,
    gain: i32,
    terminal: bool,
}
struct World {
    cells: Vec<usize>,
    room: usize,
}
impl World {
    fn new(story: &Story, grammar: &grammar::Grammar) -> Result<Self> {
        let mut cells = BTreeSet::new();
        let room = story.layout().globals as usize;
        cells.extend(room..room + 2);
        for &v in &grammar.globals {
            if v >= 19 {
                let at = room + usize::from(v - 16) * 2;
                cells.extend(at..at + 2);
            }
        }
        // V3 object entries follow 31 property defaults. Sibling order is abstracted.
        let start = story.layout().objects as usize + 62;
        for obj in story.objects()? {
            let at = start + 9 * (obj.id as usize - 1);
            cells.extend(at..at + 5);
            for field in obj.properties {
                let addr = field.address as usize;
                cells.extend(addr..addr + field.data.len());
            }
        }
        if cells
            .last()
            .is_some_and(|&a| a >= story.layout().static_base as usize)
            || room + 4 > story.layout().static_base as usize
        {
            return Err("projected cells outside dynamic memory".into());
        }
        Ok(Self {
            cells: cells.into_iter().collect(),
            room,
        })
    }
    fn observe(&self, before: &[u8], m: &Machine, reads: &Reads, terminal: bool) -> Option<Rule> {
        let after = m.memory();
        let score =
            |mem: &[u8]| i16::from_be_bytes([mem[self.room + 2], mem[self.room + 3]]) as i32;
        let gain = score(after) - score(before);
        let writes: Vec<_> = self
            .cells
            .iter()
            .copied()
            .filter(|&a| before[a] != after[a])
            .map(|a| (a, after[a]))
            .collect();
        if writes.is_empty() && gain == 0 {
            return None;
        }
        let guard = self
            .cells
            .iter()
            .copied()
            .filter(|&a| {
                a == self.room || a == self.room + 1 || before[a] != after[a] || reads.cells[a]
            })
            .map(|a| (a, before[a]))
            .collect();
        Some(Rule {
            guard,
            writes,
            gain,
            terminal,
        })
    }
}
fn turn(m: &mut Machine, line: &str, budget: u64, o: &mut impl Observer) -> Option<bool> {
    m.give(&Input::Line(line.into())).ok()?;
    match m.run(o, budget) {
        Stop::Line { .. } => Some(false),
        Stop::Quit => Some(true),
        _ => None,
    }
}
type Path = Vec<(u16, String)>;
type Prompt = (Snapshot, Path);

fn alternatives(
    m: &mut Machine,
    history: &Path,
    variants: &BTreeMap<u16, Vec<Prompt>>,
    grammar: &grammar::Grammar,
    origin: u16,
    opts: &Options,
) -> Result<Vec<Prompt>> {
    let mut outcomes = BTreeMap::new();
    let mut known = grammar.requirements(m);
    let mut enabled = vec![];
    for (index, (room, _)) in history.iter().enumerate() {
        let Some(seeds) = variants.get(room) else {
            continue;
        };
        let suffix = &history[index..];
        'variant: for (snapshot, prefix) in seeds {
            if prefix.len() + suffix.len() + 1 > opts.turns {
                continue;
            }
            m.restore(snapshot)?;
            for (expected, line) in suffix {
                if m.global(16) != *expected || turn(m, line, opts.budget, &mut ()) != Some(false) {
                    continue 'variant;
                }
            }
            if m.global(16) != origin {
                continue;
            }
            let at = m.snapshot();
            let previous = known.len();
            known.extend(grammar.requirements(m));
            if known.len() > previous {
                let mut path = prefix.clone();
                path.extend_from_slice(suffix);
                enabled.push((at.clone(), path));
            }
            for direction in &grammar.directions[&origin] {
                m.restore(&at)?;
                if turn(m, direction, opts.budget, &mut ()) == Some(false) && m.global(16) != origin
                {
                    let mut path = prefix.clone();
                    path.extend_from_slice(suffix);
                    path.push((origin, direction.clone()));
                    outcomes
                        .entry(m.global(16))
                        .or_insert_with(|| (m.snapshot(), path));
                }
            }
        }
    }
    enabled.extend(outcomes.into_values());
    Ok(enabled)
}

fn sample(
    m: &mut Machine,
    before: &[u8],
    line: &str,
    world: &World,
    budget: u64,
) -> Option<(Rule, Reads)> {
    let mut reads = Reads {
        cells: vec![false; before.len()],
        ..Default::default()
    };
    let end = turn(m, line, budget, &mut reads)?;
    if reads.reset {
        return None;
    }
    Some((world.observe(before, m, &reads, end)?, reads))
}

fn edges(opts: &Options, sha256: &str) -> Result<BTreeSet<(u32, u32)>> {
    let Some(path) = &opts.coverage else {
        return Ok(BTreeSet::new());
    };
    let data: Coverage = serde_json::from_slice(&fs::read(path)?)?;
    if data.sha256 != sha256 {
        return Err("coverage hash mismatch".into());
    }
    Ok(data.edges)
}
fn collect(
    m: &mut Machine,
    grammar: &grammar::Grammar,
    world: &World,
    opts: &Options,
) -> Result<BTreeMap<Rule, String>> {
    let mut remaining = edges(opts, &grammar.sha256)?;
    let mut edges = VecDeque::new();
    let initial = m.snapshot();
    let mut queue = VecDeque::from([(initial.clone(), Path::new())]);
    let mut variants = BTreeMap::<u16, Vec<Prompt>>::new();
    let mut rooms = BTreeSet::from([m.global(16)]);
    let mut crossed = BTreeSet::new();
    let mut contexts = BTreeSet::new();
    let mut pair_effects = BTreeSet::new();
    let mut facts: BTreeSet<_> = world.cells.iter().map(|&a| (a, m.memory()[a])).collect();
    let mut rules = BTreeMap::new();
    let progress = ProgressBar::new(opts.states.unwrap_or_default() as u64).with_style(
        ProgressStyle::with_template("{pos}/{len} prompts {per_sec} {msg}")?,
    );
    for _ in 0..opts.states.unwrap_or(usize::MAX) {
        let Some((state, history)) = queue.pop_front().or_else(|| edges.pop_front()) else {
            break;
        };
        m.restore(&state)?;
        let origin = m.global(16);
        let depth = history.len();

        let before = state.memory();
        let pairs = grammar.requirements(m);
        for line in grammar.commands(m) {
            m.restore(&state)?;
            let Some((rule, reads)) = sample(m, &before, &line, world, opts.budget) else {
                continue;
            };
            if !rule.terminal && depth + 1 < opts.turns {
                let mut novel = false;
                let mut uncovered = false;
                for edge in &reads.calls {
                    uncovered |= remaining.remove(edge);
                }
                for &effect in &rule.writes {
                    novel |= facts.insert(effect);
                }
                if origin == m.global(16) {
                    for &pair in &pairs {
                        for &effect in &rule.writes {
                            novel |= pair_effects.insert((origin, pair, effect));
                        }
                    }
                }
                rooms.insert(m.global(16));
                let combination =
                    origin == m.global(16) && contexts.insert((origin, rule.writes.clone()));
                if novel || uncovered || combination {
                    let mut path = history.clone();
                    path.push((origin, line.clone()));
                    let next = (m.snapshot(), path);
                    if combination {
                        variants.entry(origin).or_default().push(next.clone());
                    }
                    if novel {
                        queue.push_back(next)
                    } else if uncovered {
                        edges.push_back(next)
                    }
                }
            }
            rules.entry(rule).or_insert(line);
        }
        if grammar.directions.contains_key(&origin) && crossed.insert(origin) {
            m.restore(&state)?;
            for (snapshot, path) in alternatives(m, &history, &variants, grammar, origin, opts)? {
                m.restore(&snapshot)?;
                if m.global(16) != origin && !rooms.insert(m.global(16)) {
                    continue;
                }
                m.restore(&initial)?;
                for (_, line) in &path {
                    let before = m.snapshot().memory();
                    if let Some((rule, _)) = sample(m, &before, line, world, opts.budget) {
                        rules.entry(rule).or_insert_with(|| line.clone());
                    }
                }
                if path.len() < opts.turns {
                    queue.push_back((snapshot, path))
                }
            }
        }
        if opts.states.is_none() {
            progress.set_length(progress.position() + 1 + (edges.len() + queue.len()) as u64);
        }
        progress.inc(1);
        progress.set_message(format!(
            "{} rules, {} queued",
            rules.len(),
            queue.len() + edges.len()
        ));
    }
    progress.abandon();
    eprintln!(
        "{} prompts, {} locations, {} distinct rules, {} queued",
        progress.position(),
        rooms.len(),
        rules.len(),
        queue.len() + edges.len()
    );
    let mutable: BTreeSet<_> = rules
        .keys()
        .flat_map(|r| r.writes.iter().map(|w| w.0))
        .collect();
    Ok(rules
        .into_iter()
        .map(|(mut r, c)| {
            r.guard.retain(|(cell, _)| mutable.contains(cell));
            (r, c)
        })
        .collect())
}
fn start(program: &Arc<Program>, opts: &Options) -> Result<Machine> {
    let mut m = Machine::new(
        program.clone(),
        Config {
            seed: opts.seed,
            text: false,
            ..Config::default()
        },
    );
    if !matches!(m.run(&mut (), opts.budget), Stop::Line { .. }) || m.score().is_none() {
        return Err("need a V3 score story with an initial line prompt".into());
    }
    Ok(m)
}
fn solve(opts: &Options) -> Result<Vec<Input>> {
    if opts.turns == 0 || opts.states == Some(0) {
        return Err("positive bounds required".into());
    }
    let story = Story::new(fs::read(&opts.story)?)?;
    if story.layout().version != 3 {
        return Err("expected a V3 story".into());
    }
    let grammar = grammar::Grammar::read(&story, &opts.ir)?;
    let world = World::new(&story, &grammar)?;
    let program = Program::new(story);
    let mut m = start(&program, opts)?;
    let initial = m.snapshot();
    let rules = collect(&mut m, &grammar, &world, opts)?;
    let path = plan::solve(&initial, &program, &rules, opts)?;
    let mut replay = start(&program, opts)?;
    for (index, (rule, line)) in path.iter().enumerate() {
        let before = replay.snapshot().memory();
        if rule.guard.iter().any(|&(cell, v)| before[cell] != v) {
            return Err(format!("unsatisfied guard on turn {}", index + 1).into());
        }
        let end = turn(&mut replay, line, opts.budget, &mut ()).ok_or("replay failed")?;
        if end != rule.terminal
            || rule.writes.iter().any(|&(a, v)| replay.memory()[a] != v)
            || i32::from(replay.score().unwrap())
                != i32::from(i16::from_be_bytes([
                    before[world.room + 2],
                    before[world.room + 3],
                ])) + rule.gain
        {
            return Err(format!(
                "model diverged on turn {} ({line}), score {:?}",
                index + 1,
                replay.score()
            )
            .into());
        }
    }
    if replay.score().unwrap() < opts.score {
        return Err("score not reached".into());
    }
    eprintln!(
        "verified {} commands, score {}",
        path.len(),
        replay.score().unwrap()
    );
    Ok(path
        .into_iter()
        .map(|(_, line)| Input::Line(line.clone()))
        .collect())
}
fn main() -> Result<()> {
    let opts = Options::parse();
    if opts.backward {
        let story = Story::new(fs::read(&opts.story)?)?;
        let ir = serde_json::from_slice(&fs::read(&opts.ir)?)?;
        let observed = edges(&opts, &story.sha256())?;
        let report = backward::analyze(&story, &ir, &observed, opts.score)?;
        serde_json::to_writer(std::io::stdout().lock(), &report)?;
        return Ok(());
    }
    for input in solve(&opts)? {
        println!("{}", serde_json::to_string(&input)?)
    }
    Ok(())
}

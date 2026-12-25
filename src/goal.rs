//! Declared goals, the replay that judges commands against them, and their use in search.
use crate::{Goal, Outcome, State, Vm, advance, objects, relations::Relations};
use anyhow::{Context, Result, bail, ensure};
use encrusted_heart::zmachine::Step;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    sync::Arc,
};

const INSTRUCTIONS: usize = 1_000_000;

#[derive(Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Expr {
    Atom(String),
    All { all: Vec<Expr> },
    Any { any: Vec<Expr> },
    Not { not: Box<Expr> },
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    reach: Option<Expr>,
    #[serde(rename = "final")]
    last: Option<Expr>,
    never: Option<Expr>,
    #[serde(rename = "while")]
    keep: Option<Expr>,
    #[serde(default)]
    after: Vec<String>,
    by: Option<usize>,
    #[serde(default = "yes")]
    required: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    story_sha256: Option<String>,
    #[serde(default = "one")]
    seed: u32,
    goals: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Compare {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Compare {
    fn holds(self, a: i16, b: i16) -> bool {
        match self {
            Self::Eq => a == b,
            Self::Ne => a != b,
            Self::Lt => a < b,
            Self::Le => a <= b,
            Self::Gt => a > b,
            Self::Ge => a >= b,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Leaf {
    Parent(u16, u16),
    Flag(u16, u8, bool),
    Global(u8, Compare, i16),
    Property(u16, u8, Compare, i16),
    /// An object directly inside whatever a global holds.
    Within(u16, u8),
    /// The acting object directly inside another.
    Actor(u8, u16),
    Clock(Compare, i16),
    Prompt(usize),
    Room(String),
    Text(String),
    Pc(usize),
    Ended,
}

/// A predicate over one step of a run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Test {
    Leaf(Leaf, String),
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
}

/// What one command produced.
pub(crate) struct View<'a> {
    pub vm: &'a Vm,
    pub text: &'a str,
    pub visited: &'a BTreeSet<usize>,
    pub ended: bool,
}

pub(crate) fn global(mem: &[u8], slot: u8) -> i16 {
    let at = usize::from(u16::from_be_bytes([mem[12], mem[13]])) + 2 * usize::from(slot);
    i16::from_be_bytes([mem[at], mem[at + 1]])
}

/// Whether the status line shows the time.
pub(crate) fn timed(story: &[u8]) -> bool {
    story[0] == 3 && story[1] & 2 != 0
}

/// Minutes since midnight in stories whose status line shows the time.
fn clock(mem: &[u8]) -> i16 {
    global(mem, 1) * 60 + global(mem, 2)
}

/// State predicates that need the roles recovered from the story's code.
fn modeled(part: &str, story: &[u8], vm: &Vm) -> Result<Leaf> {
    let (kind, name) = part
        .strip_suffix(')')
        .and_then(|p| p.split_once('('))
        .with_context(|| format!("unknown state {part:?}"))?;
    let id = objects::resolve(name, vm)?;
    if kind == "here" {
        return Ok(Leaf::Within(id, 0));
    }
    let model = crate::ir::Model::of(vm, story)?;
    let flag = |masks: &[u32], set| {
        let [mask] = *masks else {
            bail!(
                "{} candidate attributes for {part:?}, use set=",
                masks.len()
            )
        };
        Ok(Leaf::Flag(id, mask.leading_zeros() as u8, set))
    };
    let actor = model.player.context("no player object");
    match kind {
        "carry" => Ok(Leaf::Within(id, actor?)),
        "at" => Ok(Leaf::Actor(actor?, id)),
        "open" => flag(&model.open, true),
        "closed" => flag(&model.open, false),
        "on" => flag(&model.on, true),
        "off" => flag(&model.on, false),
        _ => bail!("unknown state {part:?}"),
    }
}

impl Leaf {
    fn holds(&self, view: &View) -> bool {
        let mem = view.vm.debug_memory();
        match self {
            Self::Parent(child, dest) => objects::parent(mem, *child) == *dest,
            Self::Flag(id, bit, set) => objects::flag(mem, *id, *bit) == *set,
            Self::Global(slot, op, n) => op.holds(global(mem, *slot), *n),
            Self::Property(id, number, op, n) => {
                objects::property(mem, *id, *number).is_some_and(|value| op.holds(value, *n))
            }
            Self::Within(child, slot) => {
                let holder = global(mem, *slot) as u16;
                holder != 0 && objects::parent(mem, *child) == holder
            }
            Self::Actor(slot, dest) => objects::parent(mem, global(mem, *slot) as u16) == *dest,
            Self::Clock(op, minutes) => op.holds(clock(mem), *minutes),
            Self::Prompt(pc) => !view.ended && view.vm.debug_pc() == *pc,
            Self::Room(name) => !view.ended && view.vm.get_current_room().1 == *name,
            Self::Text(s) => view.text.contains(s),
            Self::Pc(pc) => view.visited.contains(pc),
            Self::Ended => view.ended,
        }
    }

    /// The value that kept the predicate from holding, where it is not obvious.
    fn found(&self, view: &View) -> Option<String> {
        let mem = view.vm.debug_memory();
        match self {
            Self::Parent(child, _) | Self::Within(child, _) => {
                Some(match objects::parent(mem, *child) {
                    0 => "nowhere".into(),
                    p => view.vm.get_object_name(p),
                })
            }
            Self::Property(id, number, ..) => {
                objects::property(mem, *id, *number).map(|v| v.to_string())
            }
            Self::Clock(..) => Some(format!("{}:{:02}", clock(mem) / 60, clock(mem) % 60)),
            Self::Prompt(_) => Some(format!("{:x}", view.vm.debug_pc())),
            Self::Global(slot, ..) => Some(global(mem, *slot).to_string()),
            Self::Room(_) if !view.ended => Some(view.vm.get_current_room().1),
            _ => None,
        }
    }
}

impl Test {
    /// Parse one atom. Unknown forms are errors so that a typo cannot become a text goal.
    pub(crate) fn atom(spec: &str, story: &[u8], vm: &Vm) -> Result<Self> {
        let leaf = |leaf| Ok(Self::Leaf(leaf, spec.to_owned()));
        if spec == "ended" {
            return leaf(Leaf::Ended);
        }
        if let Some(at) = spec.find(['=', '!', '<', '>'])
            && let name = spec[..at].trim()
            && (matches!(name, "score" | "turns" | "time")
                || name.starts_with("global:")
                || name.starts_with("property:"))
        {
            let rest = &spec[at..];
            let (op, value) = [
                ("!=", Compare::Ne),
                ("<=", Compare::Le),
                (">=", Compare::Ge),
                ("<", Compare::Lt),
                (">", Compare::Gt),
                ("=", Compare::Eq),
            ]
            .into_iter()
            .find_map(|(text, op)| Some((op, rest.strip_prefix(text)?)))
            .with_context(|| format!("expected a comparison in {spec:?}"))?;
            if let Some(field) = name.strip_prefix("property:") {
                let (object, number) = field
                    .rsplit_once(':')
                    .context("expected property:OBJECT:NUMBER")?;
                let id = objects::resolve(object, vm)?;
                let number = number.parse()?;
                ensure!(
                    objects::property(vm.debug_memory(), id, number).is_some(),
                    "{object} has no numeric property {number}"
                );
                return leaf(Leaf::Property(id, number, op, value.trim().parse()?));
            }
            if name == "time" {
                ensure!(timed(story), "this story shows score, not time");
                let (hour, minute) = value.split_once(':').context("expected HOUR:MINUTE")?;
                let (hour, minute): (i16, i16) = (hour.trim().parse()?, minute.trim().parse()?);
                ensure!(
                    (0..24).contains(&hour) && (0..60).contains(&minute),
                    "invalid time {value:?}"
                );
                return leaf(Leaf::Clock(op, 60 * hour + minute));
            }
            let slot = if let Some(slot) = name.strip_prefix("global:") {
                let slot = slot.parse().context("expected a global number")?;
                ensure!(slot < 240, "expected a global below 240");
                slot
            } else {
                ensure!(
                    story[0] == 3 && !timed(story),
                    "this story has no score on its status line"
                );
                1 + u8::from(name == "turns")
            };
            return leaf(Leaf::Global(slot, op, value.trim().parse()?));
        }
        let (kind, value) = spec
            .split_once('=')
            .with_context(|| format!("unknown goal {spec:?}"))?;
        ensure!(!value.is_empty(), "empty goal {spec:?}");
        match kind {
            "text" => leaf(Leaf::Text(value.into())),
            "prompt" => leaf(Leaf::Prompt(usize::from_str_radix(value, 16)?)),
            "pc" => leaf(Leaf::Pc(usize::from_str_radix(value, 16)?)),
            "room" => {
                ensure!(story[0] == 3, "only V3 stories have a status room");
                ensure!(
                    (1..=objects::count(story)).any(|id| vm.get_object_name(id) == value),
                    "unknown room {value:?}"
                );
                leaf(Leaf::Room(value.into()))
            }
            "set" | "clear" => {
                let (name, bit) = value
                    .rsplit_once(',')
                    .context("expected OBJECT,ATTRIBUTE")?;
                let bit: u8 = bit.trim().parse()?;
                let limit = objects::attributes(story);
                ensure!(bit < limit, "expected an attribute below {limit}");
                let id = objects::resolve(name, vm).or_else(|e| {
                    let robot = crate::relations::resolve(name, story, vm, true);
                    robot.map(u16::from).map_err(|_| e)
                })?;
                leaf(Leaf::Flag(id, bit, kind == "set"))
            }
            "in" if story[0] > 3 => {
                let (object, holder) = value.split_once(':').context("expected OBJECT:PARENT")?;
                let holder = objects::resolve(holder, vm)?;
                leaf(Leaf::Parent(objects::resolve(object, vm)?, holder))
            }
            "state" if story[0] > 3 => bail!("state= needs a V3 story, use in= or set="),
            "in" | "state" => {
                let mut parts = Vec::new();
                for part in value.split(';') {
                    // The solver's activation flag is a guess from the grammar. Prefer the code's.
                    if part.starts_with("on(")
                        && let Ok(role) = modeled(part, story, vm)
                    {
                        parts.push(Self::Leaf(role, spec.to_owned()));
                        continue;
                    }
                    let found = Relations::parse(part, story, vm, false)
                        .or_else(|e| Relations::parse(part, story, vm, true).map_err(|_| e));
                    let found = match found {
                        Ok(found) => found,
                        Err(e) if kind == "in" => return Err(e),
                        Err(e) => {
                            let role = modeled(part, story, vm).with_context(|| e.to_string())?;
                            parts.push(Self::Leaf(role, format!("{kind}={part}")));
                            continue;
                        }
                    };
                    let leaves =
                        (found.targets.iter())
                            .map(|&(a, b)| Leaf::Parent(a.into(), b.into()))
                            .chain(found.attributes.iter().map(|a| {
                                Leaf::Flag(a.id.into(), a.mask.leading_zeros() as u8, a.set)
                            }));
                    parts.extend(leaves.map(|l| Self::Leaf(l, format!("{kind}={part}"))));
                }
                Ok(if parts.len() == 1 {
                    parts.remove(0)
                } else {
                    Self::All(parts)
                })
            }
            _ => bail!("unknown goal {spec:?}"),
        }
    }

    pub(crate) fn parse(expr: &Expr, story: &[u8], vm: &Vm) -> Result<Self> {
        let list = |items: &[Expr]| {
            ensure!(!items.is_empty(), "empty all or any");
            items.iter().map(|e| Self::parse(e, story, vm)).collect()
        };
        Ok(match expr {
            Expr::Atom(spec) => Self::atom(spec, story, vm)?,
            Expr::All { all } => Self::All(list(all)?),
            Expr::Any { any } => Self::Any(list(any)?),
            Expr::Not { not } => Self::Not(Box::new(Self::parse(not, story, vm)?)),
        })
    }

    pub(crate) fn holds(&self, view: &View) -> bool {
        match self {
            Self::Leaf(leaf, _) => leaf.holds(view),
            Self::All(tests) => tests.iter().all(|t| t.holds(view)),
            Self::Any(tests) => tests.iter().any(|t| t.holds(view)),
            Self::Not(test) => !test.holds(view),
        }
    }

    /// The fewest predicates that would have to change, with their current values.
    fn unmet(&self, view: &View) -> Vec<String> {
        if self.holds(view) {
            return vec![];
        }
        match self {
            Self::Leaf(leaf, label) => vec![match leaf.found(view) {
                Some(value) => format!("{label} (now {value})"),
                None => label.clone(),
            }],
            Self::All(tests) => tests.iter().flat_map(|t| t.unmet(view)).collect(),
            Self::Any(tests) => {
                let options = tests.iter().map(|t| t.unmet(view));
                options.min_by_key(Vec::len).unwrap()
            }
            Self::Not(test) => vec![format!("not {}", test.label())],
        }
    }

    pub(crate) fn label(&self) -> String {
        let join = |tests: &[Self]| {
            let labels: Vec<_> = tests.iter().map(Self::label).collect();
            labels.join(", ")
        };
        match self {
            Self::Leaf(_, label) => label.clone(),
            Self::All(tests) => format!("all({})", join(tests)),
            Self::Any(tests) => format!("any({})", join(tests)),
            Self::Not(test) => format!("not {}", test.label()),
        }
    }

    pub(crate) fn addresses(&self, found: &mut BTreeSet<usize>) {
        match self {
            Self::Leaf(Leaf::Pc(pc), _) => {
                found.insert(*pc);
            }
            Self::Leaf(..) => {}
            Self::All(tests) | Self::Any(tests) => tests.iter().for_each(|t| t.addresses(found)),
            Self::Not(test) => test.addresses(found),
        }
    }

    /// The containment and state form that guided searches understand, if this is one.
    fn relations(&self) -> Option<String> {
        match self {
            Self::Leaf(Leaf::Parent(..) | Leaf::Flag(..), label) => label
                .strip_prefix("in=")
                .or_else(|| label.strip_prefix("state="))
                .map(String::from),
            Self::All(tests) => {
                let parts: Option<Vec<_>> = tests.iter().map(Self::relations).collect();
                Some(parts?.join(";"))
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Rule {
    Reach {
        test: Test,
        keep: Option<Test>,
        after: Vec<usize>,
        by: Option<usize>,
    },
    Final(Test),
    Never(Test),
}

#[derive(Clone)]
struct Declared {
    id: String,
    required: bool,
    rule: Rule,
}

/// Goals for one story and seed.
pub(crate) struct Spec {
    pub(crate) seed: u32,
    goals: Vec<Declared>,
}

/// One objective of a search: stop when `reach` holds, abandon runs that break the rest.
pub(crate) struct Objective {
    reach: Test,
    keep: Option<Test>,
    never: Vec<Test>,
    pub(crate) watch: BTreeSet<usize>,
}

/// Required goals in the order they are to be achieved. The last holds every final goal.
#[derive(Clone)]
pub(crate) struct Phase {
    pub(crate) id: String,
    pub(crate) test: Test,
    keep: Option<Test>,
    pub(crate) by: Option<usize>,
}

impl Objective {
    fn new(reach: Test, keep: Option<Test>, never: Vec<Test>) -> Self {
        let mut watch = BTreeSet::new();
        for test in never.iter().chain(&keep).chain([&reach]) {
            test.addresses(&mut watch);
        }
        Self {
            reach,
            keep,
            never,
            watch,
        }
    }

    /// Whether a step reaches the goal, or None when it breaks a constraint.
    pub(crate) fn check(&self, view: &View) -> Option<bool> {
        if self.never.iter().any(|t| t.holds(view)) {
            return None;
        }
        if self.reach.holds(view) {
            return Some(true);
        }
        self.keep.iter().all(|t| t.holds(view)).then_some(false)
    }
}

pub(crate) fn boot(story: &[u8], seed: u32) -> Vm {
    let mut vm = crate::machine(story, seed);
    crate::frotz::configure(&mut vm, seed);
    vm
}

pub(crate) fn step(
    vm: &mut Vm,
    watch: &BTreeSet<usize>,
) -> Result<(String, BTreeSet<usize>, bool)> {
    let (mut count, mut visited) = (0, BTreeSet::new());
    loop {
        let step = vm.run_until(|i| {
            if watch.contains(&i.addr) {
                visited.insert(i.addr);
            }
            count += 1;
            count > INSTRUCTIONS
        })?;
        match step.context("instruction budget exceeded")? {
            Step::Save(_) if vm.debug_memory()[0] > 3 => vm.handle_save_result(false),
            Step::Restore if vm.debug_memory()[0] > 3 => vm.handle_restore_result(),
            Step::Timer(true) => {}
            step => {
                let waits = matches!(step, Step::ReadLine | Step::ReadChar | Step::Timer(_));
                return Ok((std::mem::take(&mut vm.ui.0), visited, !waits));
            }
        }
    }
}

#[derive(Clone, Default)]
struct Progress {
    met: Option<usize>,
    broken: Option<usize>,
    initially: bool,
    now: bool,
    nearest: Option<(usize, Vec<String>)>,
    waiting: Vec<String>,
}

pub(crate) struct Verdict {
    pub(crate) passed: bool,
    pub(crate) report: Value,
}

impl Spec {
    /// Read a goal file, optionally selecting one goal with a trailing #ID, or wrap one atom.
    pub(crate) fn load(arg: &str, story: &[u8], seed: Option<u32>) -> Result<Self> {
        let file = |s: &str| {
            let path = s.rsplit_once('#').map_or(s, |(path, _)| path);
            std::path::Path::new(path).is_file()
        };
        let path = arg.strip_prefix("goals=");
        let Some(path) = path.or(Some(arg).filter(|s| file(s))) else {
            let seed = seed.unwrap_or(1);
            let vm = boot(story, seed);
            return Ok(Self {
                seed,
                goals: vec![Declared {
                    id: "goal".into(),
                    required: true,
                    rule: Rule::Reach {
                        test: Test::atom(arg, story, &vm)?,
                        keep: None,
                        after: vec![],
                        by: None,
                    },
                }],
            });
        };
        let (path, id) = match path.rsplit_once('#') {
            Some((path, id)) => (path, Some(id)),
            None => (path, None),
        };
        let text = fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?;
        let mut spec = Self::parse(&text, story).with_context(|| format!("in {path}"))?;
        if let Some(seed) = seed {
            ensure!(
                seed == spec.seed,
                "goal file is for seed {}, not {seed}",
                spec.seed
            );
        }
        if let Some(id) = id {
            spec.select(id)?;
        }
        Ok(spec)
    }

    pub(crate) fn parse(text: &str, story: &[u8]) -> Result<Self> {
        ensure!(story.len() >= 64 && story[0] == 3, "expected a V3 story");
        let file: File = serde_json::from_str(text)?;
        if let Some(expected) = &file.story_sha256 {
            let actual = crate::hex(Sha256::digest(story));
            ensure!(*expected == actual, "goal file is for another story");
        }
        let vm = boot(story, file.seed);
        let mut ids = HashMap::new();
        let mut goals = Vec::new();
        for (index, entry) in file.goals.iter().enumerate() {
            let parse = |e: &Expr| Test::parse(e, story, &vm);
            let goal = Self::declare(entry, &ids, parse)
                .with_context(|| format!("goal {:?}", entry.id))?;
            if matches!(goal.rule, Rule::Reach { .. }) {
                ids.insert(entry.id.clone(), index);
            }
            ensure!(
                goals.iter().all(|g: &Declared| g.id != goal.id),
                "repeated goal {:?}",
                goal.id
            );
            goals.push(goal);
        }
        ensure!(
            goals
                .iter()
                .any(|g| g.required && !matches!(g.rule, Rule::Never(_))),
            "expected a required reach or final goal"
        );
        Ok(Self {
            seed: file.seed,
            goals,
        })
    }

    fn declare(
        entry: &Entry,
        ids: &HashMap<String, usize>,
        parse: impl Fn(&Expr) -> Result<Test>,
    ) -> Result<Declared> {
        ensure!(
            !entry.id.is_empty() && !entry.id.contains('#'),
            "expected an id without #"
        );
        let plain = entry.keep.is_none() && entry.after.is_empty() && entry.by.is_none();
        let rule = match (&entry.reach, &entry.last, &entry.never) {
            (Some(e), None, None) => Rule::Reach {
                test: parse(e)?,
                keep: entry.keep.as_ref().map(&parse).transpose()?,
                after: entry
                    .after
                    .iter()
                    .map(|id| {
                        let found = ids.get(id).copied();
                        found.with_context(|| format!("no earlier reach goal {id:?}"))
                    })
                    .collect::<Result<_>>()?,
                by: entry.by,
            },
            (None, Some(e), None) if plain => Rule::Final(parse(e)?),
            (None, None, Some(e)) if plain => Rule::Never(parse(e)?),
            (None, Some(_), None) | (None, None, Some(_)) => {
                bail!("while, after and by belong to reach goals")
            }
            _ => bail!("expected exactly one of reach, final and never"),
        };
        Ok(Declared {
            id: entry.id.clone(),
            required: entry.required,
            rule,
        })
    }

    /// Require one goal, those it comes after and the required never goals.
    fn select(&mut self, id: &str) -> Result<()> {
        let found = self
            .goals
            .iter()
            .position(|g| g.id == id && !matches!(g.rule, Rule::Never(_)));
        let mut wanted = vec![found.with_context(|| format!("no reach or final goal {id:?}"))?];
        let mut chosen = BTreeSet::new();
        while let Some(index) = wanted.pop() {
            if chosen.insert(index)
                && let Rule::Reach { after, .. } = &self.goals[index].rule
            {
                wanted.extend(after);
            }
        }
        for (index, goal) in self.goals.iter_mut().enumerate() {
            goal.required =
                chosen.contains(&index) || goal.required && matches!(goal.rule, Rule::Never(_));
        }
        Ok(())
    }

    pub(crate) fn phases(&self) -> Vec<Phase> {
        let mut phases = Vec::new();
        let (mut ids, mut finals) = (Vec::new(), Vec::new());
        for goal in self.goals.iter().filter(|g| g.required) {
            match &goal.rule {
                Rule::Reach { test, keep, by, .. } => phases.push(Phase {
                    id: goal.id.clone(),
                    test: test.clone(),
                    keep: keep.clone(),
                    by: *by,
                }),
                Rule::Final(test) => {
                    ids.push(goal.id.as_str());
                    finals.push(test.clone());
                }
                Rule::Never(_) => {}
            }
        }
        if !finals.is_empty() {
            phases.push(Phase {
                id: ids.join("+"),
                test: Test::All(finals),
                keep: None,
                by: None,
            });
        }
        phases
    }

    fn nevers(&self) -> Vec<Test> {
        let required = self.goals.iter().filter(|g| g.required);
        required
            .filter_map(|g| match &g.rule {
                Rule::Never(test) => Some(test.clone()),
                _ => None,
            })
            .collect()
    }

    /// Replay commands from a fresh start and decide every goal.
    pub(crate) fn judge(&self, story: &[u8], commands: &[String]) -> Result<Verdict> {
        let mut watch = BTreeSet::new();
        for goal in &self.goals {
            match &goal.rule {
                Rule::Reach { test, keep, .. } => {
                    test.addresses(&mut watch);
                    keep.iter().for_each(|t| t.addresses(&mut watch));
                }
                Rule::Final(test) | Rule::Never(test) => test.addresses(&mut watch),
            }
        }
        let mut vm = boot(story, self.seed);
        let mut progress = vec![Progress::default(); self.goals.len()];
        let mut ended = false;
        for turn in 0..=commands.len() {
            if turn > 0 {
                ensure!(!ended, "command {turn} follows the end of the story");
                let state = vm.prompt();
                vm.resume_prompt(&state);
                vm.handle_input(commands[turn - 1].clone());
            }
            let (text, visited, stop) =
                step(&mut vm, &watch).with_context(|| format!("command {turn}"))?;
            ended = stop;
            let view = View {
                vm: &vm,
                text: &text,
                visited: &visited,
                ended,
            };
            for index in 0..self.goals.len() {
                let mut p = std::mem::take(&mut progress[index]);
                self.observe(index, turn, &view, &progress, &mut p);
                progress[index] = p;
            }
        }
        let mut passed = true;
        let mut rows = Vec::new();
        for (goal, p) in self.goals.iter().zip(progress) {
            let kind = match goal.rule {
                Rule::Reach { .. } => "reach",
                Rule::Final(_) => "final",
                Rule::Never(_) => "never",
            };
            let ok = match goal.rule {
                Rule::Reach { .. } => p.met.is_some(),
                Rule::Final(_) => p.now,
                Rule::Never(_) => p.broken.is_none(),
            };
            passed &= ok || !goal.required;
            let mut row = json!({"id":goal.id,"kind":kind,"required":goal.required,"passed":ok});
            if let Some(turn) = p.met {
                row["met_at"] = json!(turn);
            }
            if let Some(turn) = p.broken {
                row["broken_at"] = json!(turn);
            }
            if p.initially && kind != "never" {
                row["initially"] = json!(true);
            }
            if !p.waiting.is_empty() {
                row["waiting_for"] = json!(p.waiting);
            }
            if let Some((turn, unmet)) = p.nearest.filter(|_| !ok) {
                row["nearest"] = json!({"turn":turn,"unmet":unmet});
            }
            rows.push(row);
        }
        Ok(Verdict {
            passed,
            report: json!({"passed":passed,"seed":self.seed,"commands":commands.len(),
                "ended":ended,"goals":rows}),
        })
    }

    fn observe(&self, index: usize, turn: usize, view: &View, all: &[Progress], p: &mut Progress) {
        let test = match &self.goals[index].rule {
            Rule::Never(test) => {
                if p.broken.is_none() && test.holds(view) {
                    p.broken = Some(turn);
                }
                return;
            }
            Rule::Final(test) | Rule::Reach { test, .. } => test,
        };
        p.now = test.holds(view);
        p.initially |= turn == 0 && p.now;
        if let Rule::Reach {
            keep, after, by, ..
        } = &self.goals[index].rule
        {
            if p.met.is_some() || p.broken.is_some() {
                return;
            }
            let waiting = after.iter().filter(|&&g| all[g].met.is_none());
            p.waiting = waiting.map(|&g| self.goals[g].id.clone()).collect();
            if !p.waiting.is_empty() {
                return;
            }
            if by.is_some_and(|by| turn > by) {
                p.broken = Some(turn);
            } else if p.now {
                p.met = Some(turn);
            } else if keep.as_ref().is_some_and(|t| !t.holds(view)) {
                p.broken = Some(turn);
            }
        }
        let unmet = test.unmet(view);
        let closest = p.nearest.as_ref().map(|(_, best)| best.len());
        let last = matches!(self.goals[index].rule, Rule::Final(_));
        if last || closest.is_none_or(|n| unmet.len() <= n) {
            p.nearest = Some((turn, unmet));
        }
    }
}

fn lines(path: &str) -> Result<Vec<String>> {
    let text = fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?;
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    Ok(lines.map(String::from).collect())
}

/// Judge a command file. The process fails when a required goal does.
pub(crate) fn check(story: &[u8], args: &[String]) -> Result<()> {
    let [goals, commands] = args else {
        bail!("expected GOALS COMMANDS")
    };
    let verdict = Spec::load(goals, story, None)?.judge(story, &lines(commands)?)?;
    println!("{}", verdict.report);
    ensure!(verdict.passed, "missing required goal");
    Ok(())
}

/// Search for each required goal in turn, then judge the whole route.
pub(crate) fn search(
    story: &[u8],
    goals: &str,
    depth: usize,
    seed: Option<u32>,
    mut options: Vec<String>,
) -> Result<Vec<String>> {
    let spec = Spec::load(goals, story, seed)?;
    let mut route = Vec::new();
    options.retain(|o| {
        let prefix = o.strip_prefix("--from=").map(String::from);
        let kept = prefix.is_none();
        route.extend(prefix);
        kept
    });
    let mut route = match route.as_slice() {
        [] => vec![],
        [path] => lines(path)?,
        _ => bail!("expected one command prefix"),
    };
    let given = route.len();
    if !options.iter().any(|o| o == "--frotz") {
        options.insert(0, "--frotz".into());
    }
    let neutral = Goal::Pc(usize::MAX);
    let never = spec.nevers();
    let phases = spec.phases();
    let mut vm = boot(story, spec.seed);
    let mut state = prompt(advance(&mut vm, &neutral, false)?)?;
    for command in &route {
        state = prompt(crate::play(&mut vm, &state, command, &neutral, false)?)?;
    }
    for (index, phase) in phases.iter().enumerate() {
        eprintln!(
            "goal {}/{} {} commands={}",
            index + 1,
            phases.len(),
            phase.id,
            route.len()
        );
        vm.resume_prompt(&state);
        let here = View {
            vm: &vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        if phase.test.holds(&here) {
            continue;
        }
        let limit = (given + depth).min(phase.by.unwrap_or(usize::MAX));
        let left = limit.saturating_sub(route.len());
        ensure!(left > 0, "no moves left for goal {}", phase.id);
        let relations = phase.test.relations();
        let goal = match relations.filter(|_| never.is_empty() && phase.keep.is_none()) {
            Some(spec) => Goal::In(spec),
            None => Goal::Test(Arc::new(Objective::new(
                phase.test.clone(),
                phase.keep.clone(),
                never.clone(),
            ))),
        };
        let found = crate::solve_measured(
            story,
            goal,
            left,
            spec.seed,
            options.clone(),
            Some(state.clone()),
            &mut crate::graph::Work::default(),
        )
        .with_context(|| format!("goal {} after {} commands", phase.id, route.len()))?;
        for (at, command) in found.iter().enumerate() {
            let outcome = crate::play(&mut vm, &state, command, &neutral, false)?;
            if index + 1 == phases.len() && at + 1 == found.len() {
                break;
            }
            state = prompt(outcome)?;
        }
        route.extend(found);
    }
    let verdict = spec.judge(story, &route)?;
    eprintln!("{}", verdict.report);
    ensure!(verdict.passed, "route does not meet the declared goals");
    Ok(route)
}

fn prompt(outcome: Outcome) -> Result<State> {
    match outcome {
        Outcome::Next(state) => Ok(state),
        _ => bail!("story ended before the next goal"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &[&str] = &["open mailbox", "get leaflet", "close mailbox"];

    fn zork() -> Vec<u8> {
        fs::read("target/zork1.z3").unwrap()
    }

    fn commands(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn judge(goals: &str, list: &[&str]) -> Result<Value> {
        let story = zork();
        let spec = Spec::parse(&format!("{{\"goals\":{goals}}}"), &story)?;
        let verdict = spec.judge(&story, &commands(list))?;
        assert_eq!(verdict.report["passed"], verdict.passed);
        Ok(verdict.report)
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn atoms_read_typed_state() -> Result<()> {
        let route = ["n", "e", "open window", "w", "w", "get lamp", "light lamp"];
        let mut story = zork();
        for (clocked, atom, met) in [
            (false, "state=on(brass lantern)", 7),
            (false, "state=at(Kitchen)", 4),
            (false, "state=here(brass lantern)", 5),
            (false, "property:sword:15>=30", 0),
            (true, "time>=0:03", 3),
        ] {
            let mut story = story.clone();
            story[1] |= if clocked { 2 } else { 0 };
            let goals = format!(r#"{{"goals":[{{"id":"a","reach":"{atom}"}}]}}"#);
            let report = Spec::parse(&goals, &story)?
                .judge(&story, &commands(&route))?
                .report;
            assert_eq!(report["goals"][0]["met_at"], met, "{atom}: {report}");
        }
        let vm = boot(&story, 1);
        let prompt = format!("prompt={:x}", vm.debug_pc());
        assert!(Test::atom(&prompt, &story, &vm).is_ok());
        for wrong in ["time=1:00", "property:sword:1=0", "state=at(nowhere land)"] {
            assert!(Test::atom(wrong, &story, &vm).is_err(), "{wrong}");
        }
        story[1] |= 2;
        for wrong in ["time=noon", "time=24:00"] {
            assert!(Test::atom(wrong, &story, &vm).is_err(), "{wrong}");
        }
        Ok(())
    }

    #[test]
    fn mutated_solutions_fail() -> Result<()> {
        let story = zork();
        let spec = Spec::load("tests/goals/mailbox.json", &story, Some(1))?;
        let passes = |list: &[&str]| spec.judge(&story, &commands(list)).map(|v| v.passed);
        assert!(passes(GOOD)?);
        for (skip, command) in GOOD.iter().enumerate() {
            let mut list = GOOD.to_vec();
            list.remove(skip);
            assert!(!passes(&list)?, "without {command}");
        }
        let late = [&["wait"; 4], GOOD].concat();
        assert!(!passes(&late)?);
        assert!(!passes(&[
            "open mailbox",
            "n",
            "s",
            "get leaflet",
            "close mailbox"
        ])?);
        assert!(!passes(&[GOOD, &["quit", "y"]].concat())?);
        assert!(passes(&[GOOD, &["quit", "y", "look"]].concat()).is_err());
        assert!(Spec::load("tests/goals/mailbox.json", &story, Some(2)).is_err());
        Ok(())
    }

    #[test]
    fn order_and_deadline() -> Result<()> {
        let goals = |after: &str, by: usize| {
            format!(
                r#"[{{"id":"shut","reach":"state=closed(small mailbox)","after":[{after}],"by":{by}}}]"#
            )
        };
        let early = judge(&goals("", 9), GOOD)?;
        assert_eq!(early["goals"][0]["met_at"], 0);
        assert_eq!(early["goals"][0]["initially"], true);
        let ordered = |by: usize| {
            let rest = goals(r#""held""#, by);
            format!(
                r#"[{{"id":"held","reach":"in=leaflet:cretin"}},{}"#,
                &rest[1..]
            )
        };
        assert_eq!(judge(&ordered(3), GOOD)?["goals"][1]["met_at"], 3);
        let missed = judge(&ordered(2), GOOD)?;
        assert_eq!(missed["passed"], false);
        assert_eq!(missed["goals"][1]["broken_at"], 3);
        let blocked = judge(&ordered(9), &["open mailbox"])?;
        assert_eq!(blocked["goals"][1]["waiting_for"], json!(["held"]));
        Ok(())
    }

    #[test]
    fn atoms_and_nearest_miss() -> Result<()> {
        let row = |goal: &str, list: &[&str]| -> Result<Value> {
            let goals = format!(r#"[{{"id":"x","final":{goal}}}]"#);
            Ok(judge(&goals, list)?["goals"][0].take())
        };
        let mailbox = GOOD;
        for goal in [
            r#""turns=3""#,
            r#""turns!=2""#,
            r#""global:2>2""#,
            r#""score<1""#,
            r#""turns>=3""#,
            r#""turns<=3""#,
            r#""room=West of House""#,
            r#""text=Closed""#,
            r#"{"not":"ended"}"#,
            r#"{"any":["score=350",{"not":"in=leaflet:small mailbox"}]}"#,
        ] {
            assert_eq!(row(goal, mailbox)?["passed"], true, "{goal}");
            let negated = format!(r#"{{"not":{goal}}}"#);
            assert_eq!(row(&negated, mailbox)?["passed"], false, "{goal}");
        }
        let miss = row(
            r#"{"all":["score=350","in=leaflet:small mailbox"]}"#,
            mailbox,
        )?;
        assert_eq!(
            miss["nearest"]["unmet"],
            json!(["score=350 (now 0)", "in=leaflet:small mailbox (now cretin)"])
        );
        let choice = row(
            r#"{"any":[{"all":["score=350","turns=9"]},"ended"]}"#,
            mailbox,
        )?;
        assert_eq!(choice["nearest"]["unmet"], json!(["ended"]));
        Ok(())
    }

    #[test]
    fn address_goals_need_the_code_to_run() -> Result<()> {
        let story = zork();
        let start = format!("pc={:x}", boot(&story, 1).debug_pc());
        let goals = |kind: &str| format!(r#"[{{"id":"x","{kind}":"{start}"}}]"#);
        assert_eq!(judge(&goals("reach"), GOOD)?["goals"][0]["met_at"], 0);
        assert_eq!(judge(&goals("final"), GOOD)?["passed"], false);
        Ok(())
    }

    #[test]
    fn reject_malformed_goals() {
        for goals in [
            "[]",
            r#"[{"id":"x"}]"#,
            r#"[{"id":"x","never":"ended"}]"#,
            r#"[{"id":"x","reach":"ended","required":false}]"#,
            r#"[{"id":"x","reach":"ended","never":"ended"}]"#,
            r#"[{"id":"x","final":"ended","by":3}]"#,
            r#"[{"id":"x","reach":"ended"},{"id":"x","reach":"ended"}]"#,
            r#"[{"id":"x","reach":"ended","after":["y"]},{"id":"y","reach":"ended"}]"#,
            r#"[{"id":"x","reach":"ended","whlie":"ended"}]"#,
            r#"[{"id":"x","reach":{"all":[]}}]"#,
            r#"[{"id":"x","reach":{"all":["ended"],"any":["ended"]}}]"#,
            r#"[{"id":"x","reach":"Inside the Barrow"}]"#,
            r#"[{"id":"x","reach":"sate=carry(leaflet)"}]"#,
            r#"[{"id":"x","reach":"room=Nowhere"}]"#,
            r#"[{"id":"x","reach":"in=unicorn:Kitchen"}]"#,
            r#"[{"id":"x","reach":"in=#999:Kitchen"}]"#,
            r#"[{"id":"x","reach":"set=leaflet,32"}]"#,
            r#"[{"id":"x","reach":"global:240=1"}]"#,
            r#"[{"id":"x","reach":"score=many"}]"#,
        ] {
            assert!(judge(goals, GOOD).is_err(), "{goals}");
        }
        let other = format!(r#"{{"story_sha256":"{}","goals":[]}}"#, "0".repeat(64));
        assert!(Spec::parse(&other, &zork()).is_err());
    }

    #[test]
    fn selection_keeps_dependencies_and_constraints() -> Result<()> {
        let story = fs::read("target/suspended.z3")?;
        let ids = |arg: &str| -> Result<Vec<String>> {
            let spec = Spec::load(arg, &story, None)?;
            assert_eq!(spec.nevers().len(), 1);
            Ok(spec.phases().into_iter().map(|p| p.id).collect())
        };
        let path = "goals=tests/goals/robots.json";
        assert_eq!(ids(path)?, ["box", "wire", "fuse", "keep"]);
        assert_eq!(ids(&format!("{path}#wire"))?, ["box", "wire"]);
        assert!(ids(&format!("{path}#running")).is_err());
        Ok(())
    }

    #[test]
    fn search_meets_declared_goals_in_order() -> Result<()> {
        let words = ["open mailbox", "get leaflet", "close mailbox", "n"];
        let run = |goals: &str, extra: &[&str]| {
            let options = [extra, &words].concat();
            search(&zork(), goals, 3, None, commands(&options))
        };
        let file = "goals=tests/goals/mailbox.json";
        assert_eq!(run(file, &[])?, GOOD);
        assert_eq!(run(file, &["--graph"])?, GOOD);
        assert!(run(file, &["--graph", "--compact"]).is_err());
        assert!(search(&zork(), file, 2, None, commands(&words)).is_err());
        let prefix = tempfile::NamedTempFile::new_in("target")?;
        fs::write(prefix.path(), "open mailbox\n")?;
        let from = format!("--from={}", prefix.path().display());
        let options = commands(&[&[from.as_str()], &words[..]].concat());
        assert_eq!(search(&zork(), file, 2, None, options)?, GOOD);
        Ok(())
    }

    #[test]
    fn search_avoids_forbidden_states() -> Result<()> {
        let goals = tempfile::NamedTempFile::new_in("target")?;
        let write = |never: &str| {
            let rule = r#"{"id":"there","reach":"room=Behind House"}"#;
            fs::write(goals.path(), format!(r#"{{"goals":[{rule}{never}]}}"#))
        };
        let run = || {
            let arg = format!("goals={}", goals.path().display());
            search(&zork(), &arg, 2, None, commands(&["n", "s", "e", "w"]))
        };
        write("")?;
        let free = run()?;
        let blocked = if free[0] == "n" {
            "North of House"
        } else {
            "South of House"
        };
        write(&format!(r#",{{"id":"avoid","never":"room={blocked}"}}"#))?;
        let detour = run()?;
        assert_ne!(detour[0], free[0]);
        Ok(())
    }
}

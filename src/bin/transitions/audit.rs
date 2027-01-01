use super::{Result, Set, eval};
use dezorkify::{Config, Input, Machine, Observer, Program, Stop, Story};
use indicatif::ProgressIterator;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Arg {
    Small(u16),
    Large(u16),
    Variable(u8),
}
#[derive(Deserialize)]
struct Branch {
    when: bool,
    to: Value,
}
#[derive(Deserialize)]
struct Call {
    targets: Option<Set>,
}
#[derive(Deserialize)]
struct Rule {
    #[serde(default)]
    guards: Vec<dezorkify::zil_ir::Guard>,
    op: String,
    operands: Vec<Arg>,
    store: Option<u8>,
    branch: Option<Branch>,
    call: Option<Call>,
}

pub(super) type Bytes = BTreeMap<u32, u8>;
pub(super) fn put(bytes: &mut Bytes, at: u32, width: u8, value: u16) {
    if width == 2 {
        bytes.insert(at, (value >> 8) as u8);
    }
    bytes.insert(at + u32::from(width - 1), value as u8);
}

struct Model {
    edges: BTreeMap<u32, Set>,
    rules: BTreeMap<u32, Rule>,
    globals: u32,
    objects: u32,
    properties: BTreeMap<(u16, u16), (u32, u8)>,
}

impl Model {
    fn predict(&self, m: &Machine, rule: &Rule, bytes: &mut Bytes) -> Option<bool> {
        let op = rule.op.as_str();
        let adjust = matches!(op, "inc" | "dec" | "inc_chk" | "dec_chk");
        let mut dest = rule.store;
        if rule.branch.is_none()
            && !matches!(dest, Some(16..))
            && !adjust
            && !matches!(
                op,
                "store"
                    | "insert_obj"
                    | "remove_obj"
                    | "set_attr"
                    | "clear_attr"
                    | "put_prop"
                    | "storeb"
                    | "storew"
                    | "ret"
                    | "rtrue"
                    | "rfalse"
                    | "ret_popped"
            )
        {
            return None;
        }
        let mut frames = None;
        let mut popped = 0;
        let mut read = |v: u8| -> Option<u16> {
            if v >= 16 {
                return Some(m.global(v));
            }
            let f = frames.get_or_insert_with(|| m.frames()).last()?;
            if v == 0 {
                popped += 1;
                f.stack.get(f.stack.len().checked_sub(popped)?).copied()
            } else {
                f.locals.get(usize::from(v - 1)).copied()
            }
        };
        let mut args = Vec::with_capacity(rule.operands.len());
        for arg in &rule.operands {
            args.push(match *arg {
                Arg::Small(x) | Arg::Large(x) => x,
                Arg::Variable(v) => read(v)?,
            });
        }
        if adjust || op == "store" {
            dest = Some(*args.first()? as u8);
        }
        if adjust || op == "load" {
            args[0] = read(*args.first()? as u8)?;
        }
        let (truth, result) = eval::evaluate(op, &args, m);
        let returned = match op {
            "ret" => args.first().copied(),
            "rtrue" => Some(1),
            "rfalse" => Some(0),
            "ret_popped" => read(0),
            _ => rule
                .branch
                .as_ref()
                .filter(|b| truth == Some(b.when))
                .and_then(|b| match b.to.as_str()? {
                    "rtrue" => Some(1),
                    "rfalse" => Some(0),
                    _ => None,
                }),
        };
        if let Some(value) = returned {
            let frame = frames.get_or_insert_with(|| m.frames()).last()?;
            if let Some(v @ 16..) = frame.store {
                put(bytes, self.globals + 2 * u32::from(v - 16), 2, value);
            }
        }
        if let (Some(v @ 16..), Some(x)) = (dest, result) {
            put(bytes, self.globals + 2 * u32::from(v - 16), 2, x);
        }
        match (op, args.as_slice()) {
            ("storeb" | "storew", &[base, i, x]) => {
                let width = if op == "storeb" { 1 } else { 2 };
                put(
                    bytes,
                    base.wrapping_add(i.wrapping_mul(width)).into(),
                    width as u8,
                    x,
                );
            }
            ("put_prop", &[id, n, x]) => {
                let &(at, size) = self.properties.get(&(id, n))?;
                put(bytes, at, size, x);
            }
            ("set_attr" | "clear_attr", &[id, bit]) if id != 0 && bit < 32 => {
                let at = self.entry(id) + u32::from(bit / 8);
                let mask = 128 >> (bit % 8);
                let old = *m.memory().get(at as usize)?;
                bytes.insert(
                    at,
                    if op == "set_attr" {
                        old | mask
                    } else {
                        old & !mask
                    },
                );
            }
            ("insert_obj", &[id, parent]) => self.movement(m, bytes, id, parent),
            ("remove_obj", &[id]) => self.movement(m, bytes, id, 0),
            _ => (),
        }
        Some(truth? == rule.branch.as_ref()?.when)
    }

    fn entry(&self, id: u16) -> u32 {
        self.objects + 9 * u32::from(id - 1)
    }

    fn movement(&self, m: &Machine, b: &mut Bytes, id: u16, to: u16) {
        let o = m.objects();
        if id == 0 || id > o.count() || to > o.count() {
            return;
        }
        let old = o.parent(id);
        let next = o.sibling(id);
        if old != 0 {
            let mut prev = old;
            let mut offset = 6;
            let mut current = o.child(old);
            for _ in 0..o.count() {
                if current == id {
                    b.insert(self.entry(prev) + offset, next as u8);
                    break;
                }
                if current == 0 {
                    return;
                }
                prev = current;
                offset = 5;
                current = o.sibling(current);
            }
        }
        let sibling = if to == 0 {
            0
        } else {
            let first = b.insert(self.entry(to) + 6, id as u8);
            first.unwrap_or_else(|| o.child(to) as u8)
        };
        b.insert(self.entry(id) + 4, to as u8);
        b.insert(self.entry(id) + 5, sibling);
    }
}

#[derive(Default, Serialize)]
struct Counts {
    branches: usize,
    guards: usize,
    exact_targets: usize,
    calls: usize,
    context_calls: usize,
    changed_bytes: usize,
    random: usize,
    gaps: BTreeMap<String, usize>,
}
struct Audit<'a> {
    model: &'a Model,
    expected: Bytes,
    actual: Bytes,
    branch: Option<bool>,
    pc: u32,
    stack: Vec<BTreeMap<u32, bool>>,
    target: Option<u32>,
    counts: Counts,
    gaps: Vec<Value>,
}
impl Audit<'_> {
    fn gap(&mut self, kind: &str, pc: u32, detail: Value) {
        *self.counts.gaps.entry(kind.into()).or_default() += 1;
        self.gaps.push(json!({"pc":pc,"kind":kind,"detail":detail}));
    }
    fn flush(&mut self, m: &Machine) {
        for (at, new) in std::mem::take(&mut self.actual) {
            self.counts.changed_bytes += 1;
            let predicted = self.expected.remove(&at);
            if predicted != Some(new) {
                self.gap(
                    if predicted.is_some() {
                        "wrong_byte"
                    } else {
                        "unmodeled_byte"
                    },
                    self.pc,
                    json!([at, predicted, new]),
                );
            }
        }
        for (at, x) in std::mem::take(&mut self.expected) {
            if m.memory().get(at as usize) != Some(&x) {
                self.gap("missing_write", self.pc, json!([at, x]));
            }
        }
    }
}
impl Observer for Audit<'_> {
    const MEMORY: bool = true;
    const FLOW: bool = true;
    const STEPS: bool = true;
    fn step(&mut self, m: &Machine, pc: u32) -> bool {
        self.flush(m);
        self.pc = pc;
        self.branch = if let Some(rule) = self.model.rules.get(&pc) {
            for g in &rule.guards {
                self.counts.guards += 1;
                let actual = self.stack.last().and_then(|f| f.get(&g.pc)).copied();
                if actual != Some(g.when) {
                    self.gap("guard", pc, json!([g.pc, g.when, actual]));
                }
            }
            self.target = rule.call.as_ref().and_then(|_| {
                let packed = match *rule.operands.first()? {
                    Arg::Large(x) | Arg::Small(x) => x,
                    Arg::Variable(v @ 16..) => m.global(v),
                    Arg::Variable(v) => {
                        let frames = m.frames();
                        let f = frames.last()?;
                        if v == 0 {
                            *f.stack.last()?
                        } else {
                            *f.locals.get(v as usize - 1)?
                        }
                    }
                };
                Some(2 * u32::from(packed))
            });
            self.model.predict(m, rule, &mut self.expected)
        } else {
            self.gap("missing_instruction", pc, Value::Null);
            None
        };
        true
    }
    fn branch(&mut self, pc: u32, taken: bool) {
        self.counts.branches += 1;
        if let Some(b) = self.model.rules.get(&pc).and_then(|r| r.branch.as_ref())
            && let Some(f) = self.stack.last_mut()
        {
            f.insert(pc, taken == b.when);
        }
        if self.branch != Some(taken) {
            self.gap(
                if self.branch.is_none() {
                    "unmodeled_branch"
                } else {
                    "wrong_branch"
                },
                pc,
                json!([self.branch, taken]),
            );
        }
    }
    fn call(&mut self, pc: u32, target: u32, _: &[u16]) {
        self.counts.calls += 1;
        self.stack.push(BTreeMap::new());
        if self.target == Some(target) {
            self.counts.exact_targets += 1;
        } else {
            self.gap("wrong_target", pc, json!([self.target, target]));
        }
        if !self
            .model
            .rules
            .get(&pc)
            .and_then(|r| r.call.as_ref()?.targets.as_ref())
            .is_some_and(|ts| ts.contains(&target))
        {
            if self
                .model
                .edges
                .get(&pc)
                .is_some_and(|ts| ts.contains(&target))
            {
                self.counts.context_calls += 1;
            } else {
                self.gap("open_call", pc, json!(target));
            }
        }
    }
    fn leave(&mut self, _: u32, _: u32, _: Option<u16>) {
        if self.stack.len() > 1 {
            self.stack.pop();
        } else {
            self.stack[0].clear();
        }
    }
    fn random(&mut self, _: u32, _: i16, _: u16) {
        self.counts.random += 1;
    }
    fn write(&mut self, pc: u32, at: u32, n: u8, old: u16, new: u16) {
        self.pc = pc;
        for i in 0..n {
            let shift = 8 * (n - i - 1);
            if (old >> shift) as u8 != (new >> shift) as u8 {
                self.actual.insert(at + u32::from(i), (new >> shift) as u8);
            }
        }
    }
}

pub(super) fn run(story: Story, graph: &Value, seed: u32, files: &[PathBuf]) -> Result<Value> {
    let mut properties = BTreeMap::new();
    for obj in story.objects()? {
        for p in obj.properties {
            properties.insert((obj.id, p.id.into()), (p.address, p.data.len() as u8));
        }
    }
    let model = Model {
        edges: serde_json::from_value(graph["edges"].clone())?,
        rules: serde_json::from_value(graph["nodes"].clone())?,
        objects: story.layout().objects + 62,
        globals: story.layout().globals,
        properties,
    };
    let dictionary = super::input::Dictionary::new(&story)?;
    let program = Program::new(story);
    let mut reports = Vec::new();
    for file in files {
        let mut m = Machine::new(
            program.clone(),
            Config {
                seed,
                text: false,
                ..Config::default()
            },
        );
        let mut a = Audit {
            model: &model,
            pc: 0,
            branch: None,
            expected: Bytes::new(),
            actual: Bytes::new(),
            stack: vec![BTreeMap::new()],
            target: None,
            counts: Counts::default(),
            gaps: Vec::new(),
        };
        let mut turns = Vec::new();
        let lines = fs::read_to_string(file)?;
        let mut stop = m.run(&mut a, 1_000_000);
        a.flush(&m);
        let boot = std::mem::take(&mut a.gaps);
        a.counts = Counts::default();
        for cmd in lines.lines().collect::<Vec<_>>().into_iter().progress() {
            if !matches!(stop, Stop::Line { .. }) {
                return Err(format!("unexpected stop {stop:?}").into());
            }
            a.pc = m.pc();
            if let Some(rule) = model.rules.get(&a.pc) {
                let address = |arg: &Arg| match *arg {
                    Arg::Small(n) | Arg::Large(n) => Some(u32::from(n)),
                    Arg::Variable(v @ 16..) => Some(u32::from(m.global(v))),
                    _ => None,
                };
                if let [text, parse, ..] = rule.operands.as_slice()
                    && let (Some(t), Some(p)) = (address(text), address(parse))
                    && let Some(&limit) = m.memory().get(p as usize)
                {
                    dictionary.predict(cmd, t, p, limit, &mut a.expected);
                }
            }
            m.give(&Input::Line(cmd.into()))?;
            stop = m.run(&mut a, 1_000_000);
            if !matches!(stop, Stop::Line { .. } | Stop::Quit) {
                return Err(format!("incomplete replay {stop:?}").into());
            }
            a.flush(&m);
            turns.push(json!({"input":cmd,"score":m.score(),"gaps":std::mem::take(&mut a.gaps)}));
        }
        reports.push(
            json!({"file":file,"boot_gaps":boot,"totals":a.counts,"turns":turns,"score":m.score()}),
        );
    }
    Ok(json!({"story":graph["story"],"seed":seed,"reports":reports}))
}

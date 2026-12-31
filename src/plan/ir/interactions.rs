//! Bind IR command roots to conditional writes, independently of search targets.
use super::{
    coverage::{self, Coverage, Write},
    world::Scope,
    *,
};
use crate::parser::{Intent, Syntax};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Arg {
    Actor,
    Direct,
    Indirect,
    Room,
    Action,
    Fixed(u16),
}

#[derive(Clone, Copy)]
struct Binding {
    actor: u16,
    room: u16,
    action: u16,
    direct: u16,
    indirect: u16,
}

impl Binding {
    fn get(self, var: Arg) -> u16 {
        match var {
            Arg::Actor => self.actor,
            Arg::Room => self.room,
            Arg::Direct => self.direct,
            Arg::Indirect => self.indirect,
            Arg::Action => self.action,
            Arg::Fixed(n) => n,
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Condition {
    Flag(Arg, u8, bool),
    Parent(Arg, Arg, bool),
    Equal(Arg, Vec<Arg>, bool),
    Global(u8, Vec<u16>, bool),
}

impl Condition {
    fn holds(&self, mem: &[u8], b: Binding) -> bool {
        match self {
            Self::Flag(o, bit, v) => b.get(*o) != 0 && objects::flag(mem, b.get(*o), *bit) == *v,
            Self::Parent(o, p, w) => (objects::parent(mem, b.get(*o)) == b.get(*p)) == *w,
            Self::Equal(x, ys, w) => ys.iter().any(|y| b.get(*x) == b.get(*y)) == *w,
            Self::Global(s, ys, w) => ys.contains(&(goal::global(mem, *s) as u16)) == *w,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    Flag(Arg, u8, bool),
    Parent(Arg, Arg),
}

impl Change {
    fn bind(self, b: Binding) -> Option<Leaf> {
        match self {
            Self::Flag(o, bit, v) if b.get(o) != 0 => Some(Leaf::Flag(b.get(o), bit, v)),
            Self::Parent(o, p) if b.get(o) != 0 && b.get(o) != b.get(p) => {
                Some(Leaf::Parent(b.get(o), b.get(p)))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Pattern {
    syntax: usize,
    pc: u32,
    conditions: Vec<Condition>,
    change: Change,
}

impl Pattern {
    fn compatible(&self, row: &Value, target: Option<u16>) -> bool {
        let object = match self.change {
            Change::Flag(o, ..) | Change::Parent(o, _) => o,
        };
        let arity = rows(&row["slots"]).len();
        let known = |arg: Arg| match arg {
            Arg::Fixed(n) => Some(n),
            Arg::Action => row["action"].as_u64().and_then(|n| u16::try_from(n).ok()),
            Arg::Indirect if arity < 2 => Some(0),
            Arg::Direct if arity == 0 => Some(0),
            _ if arg == object => target,
            _ => None,
        };
        if known(object).is_some_and(|n| n == 0 || target.is_some_and(|t| t != n)) {
            return false;
        }
        self.conditions.iter().all(|test| match test {
            Condition::Equal(x, ys, w) => known(*x).is_none_or(|v| {
                let mut unknown = false;
                for &y in ys {
                    match known(y) {
                        Some(n) if n == v => return *w,
                        None => unknown = true,
                        _ => (),
                    }
                }
                unknown || !w
            }),
            Condition::Flag(o, ..) => known(*o) != Some(0),
            _ => true,
        })
    }
}

struct Frame<'a> {
    variables: &'a HashMap<u64, Arg>,
    count: u16,
    locals: &'a [Option<Arg>],
}

fn fixed(v: &Value) -> Option<Arg> {
    Some(Arg::Fixed(v.as_u64()?.try_into().ok()?))
}

impl Frame<'_> {
    fn arg(&self, ins: &Value, i: usize) -> Option<Arg> {
        let operand = &ins["operands"][i];
        if let Some(n) = literal(operand) {
            return Some(Arg::Fixed(n.try_into().ok()?));
        }
        let source = match rows(&ins["origins"][i]) {
            [source] => source,
            [] => return self.variables.get(&operand["variable"].as_u64()?).copied(),
            _ => return None,
        };
        if let Some(value) = fixed(&source["constant"]) {
            return Some(value);
        }
        let v = source["variable"].as_u64()?;
        match v {
            1..=15 => *self.locals.get(v as usize - 1)?,
            _ => self.variables.get(&v).copied(),
        }
    }

    fn object(&self, ins: &Value, i: usize, site: &Value) -> Option<Arg> {
        match fixed(&site["operands"][i]).or_else(|| self.arg(ins, i))? {
            Arg::Fixed(id) if id > self.count => None,
            Arg::Action => None,
            arg => Some(arg),
        }
    }

    fn guard(&self, ins: &Value, when: bool) -> Option<Condition> {
        let args = rows(&ins["operands"]);
        let x = args.first()?;
        let object = |i| self.object(ins, i, &Value::Null);
        match ins["op"].as_str()? {
            "test_attr" => Some(Condition::Flag(object(0)?, bit(ins)?, when)),
            "jin" => Some(Condition::Parent(object(0)?, object(1)?, when)),
            op @ ("je" | "jz") => {
                let values = if op == "jz" {
                    vec![Arg::Fixed(0)]
                } else {
                    (1..args.len())
                        .map(|i| self.arg(ins, i))
                        .collect::<Option<_>>()?
                };
                if let Some(arg) = self.arg(ins, 0) {
                    return Some(Condition::Equal(arg, values, when));
                }
                let slot = u8::try_from(x["variable"].as_u64()?)
                    .ok()?
                    .checked_sub(16)?;
                let values = values
                    .iter()
                    .map(|v| match v {
                        Arg::Fixed(n) => Some(*n),
                        _ => None,
                    })
                    .collect::<Option<_>>()?;
                Some(Condition::Global(slot, values, when))
            }
            _ => None,
        }
    }

    fn effect(&self, ins: &Value, site: &Value, body: &[Value]) -> Option<Change> {
        let x = self.object(ins, 0, site)?;
        match ins["op"].as_str()? {
            op @ ("set_attr" | "clear_attr") => Some(Change::Flag(x, bit(ins)?, op == "set_attr")),
            "remove_obj" => Some(Change::Parent(x, Arg::Fixed(0))),
            "insert_obj" => {
                let dest = self.object(ins, 1, site).or_else(|| {
                    let [src] = rows(&ins["origins"][1]) else {
                        return None;
                    };
                    let load = body
                        .iter()
                        .find(|i| i["pc"] == src["result"] && i["op"] == "get_parent")?;
                    (self.arg(load, 0) == Some(Arg::Actor)).then_some(Arg::Room)
                })?;
                Some(Change::Parent(x, dest))
            }
            _ => None,
        }
    }
}

fn bit(ins: &Value) -> Option<u8> {
    literal(&ins["operands"][1])
        .filter(|&n| n < 32)
        .map(|n| n as u8)
}

fn position(v: &Value) -> Option<usize> {
    v.as_u64()?.try_into().ok()
}

fn field(region: &Value) -> bool {
    region["kind"] == "attribute" || region["kind"] == "link" && region["link"] == "parent"
}

struct Catalog {
    patterns: BTreeSet<Pattern>,
    stats: Value,
}

impl Catalog {
    fn compile(ir: &Value, vm: &Vm) -> Result<Self> {
        let code = decode(ir, vm)?;
        let d = &ir["dependencies"];
        let outcomes = &ir["outcomes"];
        let paths = &ir["effect_paths"];
        ensure!(
            ir["version"] == 3
                && ir["schema"][1].as_u64().is_some_and(|v| v >= 5)
                && d["regions"].is_array()
                && d["contexts"].is_array()
                && d["summaries"].is_array()
                && outcomes["alternatives"].is_array(),
            "interactions require recovered V3 ZIL IR 1.5 dependencies and outcomes"
        );
        let mut variables = HashMap::from([(16, Arg::Room)]);
        for (v, names) in d["bindings"].as_object().into_iter().flatten() {
            let [name] = rows(names) else { continue };
            if let Some(arg) = role_arg(name) {
                variables.insert(v.parse()?, arg);
            }
        }
        let writers: BTreeSet<(u64, u32)> = rows(&d["regions"])
            .iter()
            .filter(|r| field(r))
            .flat_map(|r| rows(&r["writers"]))
            .filter_map(|w| Some((w["routine"].as_u64()?, w["pc"].as_u64()?.try_into().ok()?)))
            .collect();
        let roots = rows(&paths["roots"]);
        let contexts = rows(&paths["contexts"]);
        let mut patterns = BTreeSet::new();
        let mut syntax = BTreeMap::<u64, Vec<usize>>::new();
        let mut starts = Vec::new();
        for alt in rows(&outcomes["alternatives"]) {
            let (Some(idx), Some(action)) = (position(&alt["syntax"]), alt["action"].as_u64())
            else {
                continue;
            };
            ensure!(
                ir["syntax"]["alternatives"][idx]["action"] == action,
                "invalid outcome syntax link"
            );
            syntax.entry(action).or_default().push(idx);
            for root in rows(&alt["roots"]).iter().filter_map(position) {
                starts.push((root, Some(idx)));
            }
        }
        starts.extend(
            rows(&outcomes["receiver_roots"])
                .iter()
                .filter_map(position)
                .map(|i| (i, None)),
        );
        let mut unknown = BTreeSet::new();
        let mut reachable = BTreeSet::new();
        for (i, alternative) in starts {
            let root = roots
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("invalid outcome root {i}"))?;
            let Some(start) = position(&root["context"]) else {
                continue;
            };
            let Some(summary) = position(&d["contexts"][start]).map(|id| &d["summaries"][id])
            else {
                continue;
            };
            if summary["unknown"] != false {
                unknown.insert(i);
            }
            let writes = rows(&summary["may_write"])
                .iter()
                .filter_map(position)
                .any(|id| field(&d["regions"][id]));
            if !writes {
                continue;
            }
            reachable.insert(i);
            let mut initial = Vec::new();
            if alternative.is_none() {
                let phase = rows(&code.dispatcher["stages"])
                    .iter()
                    .filter(|s| s["pc"] == root["stage"])
                    .flat_map(|s| rows(&s["sources"]))
                    .find(|s| s["read"] == root["read"])
                    .and_then(|s| role_arg(&s["phase"]));
                let (Some(arg), Some(id)) = (phase, root["receiver"].as_u64()) else {
                    continue;
                };
                initial.push(Condition::Equal(
                    arg,
                    vec![Arg::Fixed(id.try_into()?)],
                    true,
                ));
            }
            let entry = rows(&paths["contexts"][start]["arguments"])
                .iter()
                .map(fixed)
                .collect::<Vec<_>>();
            let mut work = vec![(start, entry, initial)];
            let mut seen = HashMap::<_, Vec<Vec<Condition>>>::new();
            while let Some((c, locals, path)) = work.pop() {
                // A weaker set of entry conditions already covers every continuation.
                let prior_paths = seen.entry((c, locals.clone())).or_default();
                if prior_paths
                    .iter()
                    .any(|prior| prior.iter().all(|p| path.contains(p)))
                {
                    continue;
                }
                prior_paths.push(path.clone());
                let Some(ctx) = contexts.get(c) else { continue };
                let Some(routine) = ctx["routine"].as_u64() else {
                    continue;
                };
                if code.dispatcher["routine"] == routine {
                    continue;
                }
                let Some(&body) = code.bodies.get(&routine) else {
                    continue;
                };
                let frame = Frame {
                    variables: &variables,
                    count: vm.game.objects(),
                    locals: &locals,
                };
                for site in rows(&ctx["sites"]) {
                    let Some(pc) = site["pc"].as_u64() else {
                        continue;
                    };
                    let is_write = writers.contains(&(routine, pc as u32));
                    if !is_write && rows(&site["callees"]).is_empty() {
                        continue;
                    }
                    let Some(ins) = body.iter().find(|s| s["pc"] == pc) else {
                        continue;
                    };
                    let mut tests = path.clone();
                    tests.extend(guards(body, site).filter_map(|(t, w)| frame.guard(t, w)));
                    for callee in rows(&site["callees"]).iter().filter_map(position) {
                        let args = rows(&paths["contexts"][callee]["arguments"])
                            .iter()
                            .enumerate()
                            .map(|(j, value)| fixed(value).or_else(|| frame.arg(ins, j + 1)))
                            .collect();
                        work.push((callee, args, tests.clone()));
                    }
                    if !is_write {
                        continue;
                    }
                    let Some(change) = frame.effect(ins, site, body) else {
                        continue;
                    };
                    let ids = if let Some(idx) = alternative {
                        vec![idx]
                    } else {
                        tests
                            .iter()
                            .filter_map(|t| match t {
                                Condition::Equal(Arg::Action, values, true) => Some(values),
                                _ => None,
                            })
                            .flatten()
                            .filter_map(|v| match v {
                                Arg::Fixed(a) => syntax.get(&u64::from(*a)),
                                _ => None,
                            })
                            .flatten()
                            .copied()
                            .collect()
                    };
                    for idx in ids {
                        let pattern = Pattern {
                            syntax: idx,
                            pc: pc as u32,
                            conditions: tests.clone(),
                            change,
                        };
                        if pattern.compatible(&ir["syntax"]["alternatives"][idx], None) {
                            patterns.insert(pattern);
                        }
                    }
                }
            }
        }
        let stats = json!({
            "roots":roots.len(),
            "counter_variables":rows(&ir["totals"]["counters"]).len(),
            "object_writers":writers.len(),
            "linked_writers":patterns.iter().map(|p|p.pc).collect::<BTreeSet<_>>().len(),
            "alternatives":rows(&outcomes["alternatives"]).len(),
            "linked_alternatives":patterns.iter().map(|p|p.syntax).collect::<BTreeSet<_>>().len(),
            "roots_with_object_writes":reachable.len(),"unknown_roots":unknown.len(),
            "unknown":outcomes["unknown"],"patterns":patterns.len()
        });
        Ok(Self { patterns, stats })
    }
}

fn role_arg(name: &Value) -> Option<Arg> {
    match name.as_str()? {
        "direct" => Some(Arg::Direct),
        "indirect" => Some(Arg::Indirect),
        "actor" => Some(Arg::Actor),
        "action" => Some(Arg::Action),
        "room" => Some(Arg::Room),
        _ => None,
    }
}

pub(crate) fn interactions(story: &[u8], ir: &Value, object: Option<&str>) -> Result<Value> {
    let mut vm = goal::boot(story, 1)?;
    let mut catalog = Catalog::compile(ir, &vm)?;
    let target = object.map(|s| objects::resolve(s, &vm)).transpose()?;
    let syntax = &ir["syntax"]["alternatives"];
    if let Some(id) = target {
        begin(&mut vm, &[])?;
        let code = decode(ir, &vm)?;
        let mut world = code.exits(&mut vec![]);
        world.bind(&code, &vm, &BTreeSet::new());
        catalog.patterns.retain(|p| {
            let subject = match p.change {
                Change::Flag(o, ..) | Change::Parent(o, _) => o,
            };
            let eligible = match subject {
                Arg::Actor => world.actor(id),
                Arg::Room => world.rooms.contains(&id),
                _ => true,
            };
            eligible && p.compatible(&syntax[p.syntax], target)
        });
    }
    let mut forms = BTreeMap::new();
    let mut globals = BTreeSet::new();
    for pattern in &catalog.patterns {
        forms.entry(pattern.syntax).or_insert_with(|| {
            let row=&syntax[pattern.syntax];
            json!({"action":row["action"],"verbs":aliases(row).collect::<Vec<_>>(),"slots":row["slots"]})
        });
        for test in &pattern.conditions {
            if let Condition::Global(slot, ..) = test {
                globals.insert(u64::from(*slot) + 16);
            }
        }
    }
    let writers = rows(&ir["dependencies"]["regions"])
        .iter()
        .enumerate()
        .filter(|(_, r)| !rows(&r["writers"]).is_empty())
        .filter(|(_, r)| match r["kind"].as_str() {
            Some("global") => r["variable"].as_u64().is_some_and(|v| globals.contains(&v)),
            Some("attribute" | "property") => true,
            _ => field(r),
        })
        .filter(|(_, r)| {
            target.is_none_or(|t| r["object"].as_u64().is_none_or(|o| o == u64::from(t)))
        })
        .collect::<BTreeMap<_, _>>();
    Ok(json!({
        "story_sha256":ir["story"]["sha256"],"summary":catalog.stats,"target":target,
        "forms":forms,"patterns":catalog.patterns,"writers":writers
    }))
}

#[derive(Default, Serialize)]
struct Counts {
    offered: usize,
    executed: usize,
    bound: usize,
    verified: usize,
    verified_writers: BTreeSet<u32>,
}

struct Probe {
    command: String,
    intent: Intent,
    effects: BTreeSet<(u32, Leaf)>,
}

struct Form {
    action: u16,
    slots: Vec<bool>,
    row: Value,
    patterns: Vec<Pattern>,
}

impl Form {
    fn accepts(&self, mem: &[u8], scope: &Scope, slot: usize, id: u16) -> bool {
        let Some(&held) = self.slots.get(slot) else {
            return id == 0;
        };
        !held || objects::parent(mem, id) == scope.actor
    }
}

pub(crate) struct Interactions {
    forms: Vec<Form>,
    names: HashMap<u16, String>,
    stats: Value,
    counts: Counts,
    coverage: Coverage,
    seen: HashSet<(Intent, u16, u16, u16, u32)>,
    probes: Vec<Probe>,
}

impl Interactions {
    pub(crate) fn new(ir: &Value, vm: &Vm, syntax: &Syntax) -> Result<Self> {
        let catalog = Catalog::compile(ir, vm)?;
        let mut forms = BTreeMap::new();
        for pattern in catalog.patterns {
            let row = &ir["syntax"]["alternatives"][pattern.syntax];
            let Some(action) = row["action"].as_u64().and_then(|v| u16::try_from(v).ok()) else {
                continue;
            };
            let slots = rows(&row["slots"]);
            if slots.len() > 2 || row["arity"] != slots.len() || syntax.movement(action) {
                continue;
            }
            forms
                .entry(pattern.syntax)
                .or_insert_with(|| Form {
                    action,
                    slots: slots
                        .iter()
                        .map(|s| {
                            let flags = rows(&s["search_flags"]);
                            let has = |name: &str| flags.iter().any(|v| v == name);
                            (has("HAVE") || has("HELD") && !has("IN-ROOM") && !has("ON-GROUND"))
                                && !has("TAKE")
                        })
                        .collect(),
                    row: row.clone(),
                    patterns: vec![],
                })
                .patterns
                .push(pattern);
        }
        let names = (1..=vm.game.objects())
            .filter_map(|id| {
                syntax
                    .distinct(id)
                    .or_else(|| handlers::phrase(ir, id.into()))
                    .map(|name| (id, name))
            })
            .collect();
        Ok(Self {
            forms: forms.into_values().collect(),
            names,
            stats: catalog.stats,
            counts: Counts::default(),
            coverage: Coverage::new(ir),
            seen: HashSet::new(),
            probes: vec![],
        })
    }

    pub(crate) fn command(&self, offset: usize) -> &str {
        &self.probes[offset].command
    }

    pub(crate) fn offers(&mut self, view: &goal::View, world: &World, base: usize) -> Vec<usize> {
        let mem = view.vm.memory();
        let mut candidates = BTreeMap::<String, Probe>::new();
        for scope in world.interaction_scopes(mem, view.vm.game.objects()) {
            let objects = |slot| {
                if slot {
                    scope.objects.as_slice()
                } else {
                    &[0u16][..]
                }
            };
            for form in &self.forms {
                for &direct in objects(!form.slots.is_empty()) {
                    if !form.accepts(mem, &scope, 0, direct) {
                        continue;
                    }
                    for &indirect in objects(form.slots.len() == 2) {
                        if !form.accepts(mem, &scope, 1, indirect) {
                            continue;
                        }
                        let b = Binding {
                            actor: scope.actor,
                            room: scope.room,
                            action: form.action,
                            direct,
                            indirect,
                        };
                        let intent = Intent {
                            actor: Some(b.actor),
                            action: b.action,
                            direct,
                            indirect,
                        };
                        for p in &form.patterns {
                            if !p.conditions.iter().all(|test| test.holds(mem, b)) {
                                continue;
                            }
                            let Some(effect) = p.change.bind(b) else {
                                continue;
                            };
                            if effect.holds(view) {
                                continue;
                            }
                            let key = (
                                intent,
                                b.room,
                                objects::parent(mem, direct),
                                objects::parent(mem, indirect),
                                p.pc,
                            );
                            if self.seen.contains(&key) {
                                continue;
                            }
                            let noun = |item| {
                                if item == 0 {
                                    Some("")
                                } else {
                                    self.names.get(&item).map(String::as_str)
                                }
                            };
                            let Some(first) = noun(direct) else { continue };
                            let Some(body) = handlers::commands(&form.row, first, noun(indirect))
                                .into_iter()
                                .min_by(|a, b| (a.len(), a).cmp(&(b.len(), b)))
                            else {
                                continue;
                            };
                            let command = format!("{}{body}", scope.prefix);
                            if command.contains(['\n', '\r']) {
                                continue;
                            }
                            self.seen.insert(key);
                            let probe =
                                candidates.entry(command.clone()).or_insert_with(|| Probe {
                                    command,
                                    intent,
                                    effects: BTreeSet::new(),
                                });
                            if probe.intent == intent {
                                probe.effects.insert((p.pc, effect));
                            }
                        }
                    }
                }
            }
        }
        let start = base + self.probes.len();
        self.counts.offered += candidates.len();
        self.probes.extend(candidates.into_values());
        (start..base + self.probes.len()).collect()
    }

    pub(crate) fn observe(
        &mut self,
        offset: Option<usize>,
        before: &[u8],
        view: &goal::View,
        writes: &[Write],
        hit: Option<Intent>,
    ) {
        self.coverage
            .observe(before, view.vm.memory(), view.vm.game.objects(), writes);
        let Some(probe) = offset.map(|i| &self.probes[i]) else {
            return;
        };
        self.counts.executed += 1;
        if hit != Some(probe.intent) {
            return;
        }
        self.counts.bound += 1;
        let mut verified = false;
        for (pc, effect) in &probe.effects {
            if coverage::last(view.vm.memory(), writes, effect) == Some(*pc) && effect.holds(view) {
                verified = true;
                self.counts.verified_writers.insert(*pc);
            }
        }
        self.counts.verified += usize::from(verified);
    }
    pub(crate) fn report(&self) -> Value {
        json!({"static":self.stats,"predictions":self.counts,"observed":self.coverage.report()})
    }
}

#[cfg(test)]
mod tests;

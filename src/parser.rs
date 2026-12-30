//! Enumerate parser dispatches from one unchanged input prompt.
mod lexicon;
#[cfg(test)]
mod tests;

use crate::{
    script,
    vm::{Game, INSTRUCTIONS, State, Vm},
};
use anyhow::{Context, Result, bail, ensure};
use dezorkify::{Input, InputError, Machine, Observer, Snapshot, Stop};
use rayon::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Pairs {
    None,
    Profiles,
    #[default]
    Active,
    All,
}

#[derive(Default)]
struct Options {
    ir: Option<String>,
    seed: u32,
    prefix: Vec<String>,
    aliases: bool,
    pairs: Pairs,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut o = Self {
            seed: 1,
            ..Self::default()
        };
        for arg in args {
            match arg.split_once('=') {
                Some(("--seed", n)) => o.seed = n.parse()?,
                Some(("--ir", s)) => o.ir = Some(s.to_owned()),
                Some(("--from", s)) => {
                    o.prefix = fs::read_to_string(s)?.lines().map(String::from).collect()
                }
                None if arg == "--aliases" => o.aliases = true,
                Some(("--pairs", mode)) => {
                    o.pairs = match mode {
                        "none" => Pairs::None,
                        "profiles" => Pairs::Profiles,
                        "active" => Pairs::Active,
                        "all" => Pairs::All,
                        _ => bail!("unknown pair mode {mode}"),
                    }
                }
                _ => bail!("unknown parser option {arg}"),
            }
        }
        Ok(o)
    }
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn word(v: &Value) -> Option<&str> {
    v["text"].as_str().filter(|s| {
        !s.is_empty()
            && !s.contains([',', '.', ';', '"'])
            && !s.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}

struct Dispatch {
    routine: u32,
    entry: u32,
    actor: Option<u8>,
    roles: [u8; 3],
    stages: Vec<u32>,
}
impl Dispatch {
    fn new(ir: &Value, game: &Game) -> Result<Self> {
        ensure!(
            matches!(rows(&ir["schema"]),[a,b] if *a==1 && b.as_u64().is_some_and(|n|n>=4)),
            "expected ZIL IR 1.4 or later in major version 1"
        );
        ensure!(
            ir["story"]["sha256"] == game.program.story().sha256()
                && ir["version"] == game.version(),
            "IR is for another story"
        );
        let d = &ir["dispatch"];
        let routine = u32::try_from(d["perform"].as_u64().context("missing unique dispatcher")?)?;
        let dispatcher = rows(&d["candidates"])
            .iter()
            .find(|r| r["routine"] == routine)
            .context("missing dispatcher metadata")?;
        let global = |key: &str| match rows(&dispatcher[key]) {
            [id] => id
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|&n| n >= 16),
            _ => None,
        };
        let roles = ["action", "direct", "indirect"].map(global);
        let [Some(action), Some(direct), Some(indirect)] = roles else {
            bail!("ambiguous dispatcher roles")
        };
        let mut stages = rows(&dispatcher["stages"])
            .iter()
            .filter(|s| !rows(&s["sources"]).is_empty())
            .filter_map(|s| u32::try_from(s["pc"].as_u64()?).ok())
            .collect::<Vec<_>>();
        ensure!(!stages.is_empty(), "no recovered handler call sites");
        stages.sort_unstable();
        let entry = rows(&ir["routines"])
            .iter()
            .find(|r| r["id"] == routine)
            .and_then(|r| r["entry"].as_u64())
            .context("missing dispatcher entry")?;
        Ok(Self {
            routine,
            entry: entry.try_into()?,
            actor: global("actor"),
            roles: [action, direct, indirect],
            stages,
        })
    }
}

struct Watch<'a> {
    d: &'a Dispatch,
    entered: bool,
}
impl Observer for Watch<'_> {
    const STEPS: bool = true;
    fn step(&mut self, _: &Machine, pc: u32) -> bool {
        if pc == self.d.entry {
            self.entered = true;
        }
        !self.entered || pc < self.d.stages[0] || self.d.stages.binary_search(&pc).is_err()
    }
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq, Serialize, Debug)]
struct Binding {
    actor: Option<u16>,
    action: u16,
    direct: u16,
    indirect: u16,
    stage: u32,
}

#[derive(Default, Serialize)]
struct Counts {
    dispatch: usize,
    line: usize,
    intercepted: usize,
    key: usize,
    quit: usize,
    too_long: usize,
    fault: usize,
    budget: usize,
}

enum ResultKind {
    Hit(Binding),
    Line,
    Intercepted,
    Key,
    Quit,
    Long,
    Fault,
    Budget,
}

fn probe(
    vm: &mut Machine,
    prompt: &Snapshot,
    dispatch: &Dispatch,
    line: String,
) -> Result<ResultKind> {
    vm.restore(prompt).expect("snapshot from same story");
    match vm.give(&Input::Line(line)) {
        Ok(()) => (),
        Err(InputError::Long) => return Ok(ResultKind::Long),
        Err(e) => bail!("expected line input: {e:?}"),
    }
    let mut watch = Watch {
        d: dispatch,
        entered: false,
    };
    Ok(match vm.run(&mut watch, INSTRUCTIONS) {
        Stop::Observer => {
            let [action, direct, indirect] = dispatch.roles.map(|id| vm.global(id));
            ResultKind::Hit(Binding {
                actor: dispatch.actor.map(|n| vm.global(n)),
                action,
                direct,
                indirect,
                stage: vm.pc(),
            })
        }
        Stop::Line { .. } if watch.entered => ResultKind::Intercepted,
        Stop::Line { .. } => ResultKind::Line,
        Stop::Key { .. } => ResultKind::Key,
        Stop::Quit => ResultKind::Quit,
        Stop::Fault(_) => ResultKind::Fault,
        Stop::Budget => ResultKind::Budget,
    })
}

fn aliases(row: &Value, all: bool) -> Vec<&str> {
    let mut names: Vec<_> = rows(&row["aliases"]).iter().filter_map(word).collect();
    if !all {
        names.sort_unstable_by_key(|s| (s.len(), *s));
        names.truncate(1);
    }
    names
}

#[derive(Default)]
struct Forms {
    words: BTreeSet<String>,
    unary: BTreeSet<String>,
    binary: BTreeSet<(String, String)>,
}
impl Forms {
    fn new(ir: &Value, all: bool) -> Self {
        let mut forms = Self::default();
        forms.words.extend(
            rows(&ir["dictionary"])
                .iter()
                .filter_map(word)
                .map(str::to_owned),
        );
        fn prep(slot: &Value, all: bool) -> Vec<&str> {
            if slot["preposition"].is_null() {
                vec![""]
            } else {
                aliases(slot, all)
            }
        }
        for row in rows(&ir["syntax"]["alternatives"]) {
            let slots = rows(&row["slots"]);
            if row["arity"] != slots.len() {
                continue;
            }
            for verb in aliases(row, all) {
                forms.words.insert(verb.to_owned());
                let [first, rest @ ..] = slots else { continue };
                for a in prep(first, all) {
                    let prefix = if a.is_empty() {
                        format!("{verb} ")
                    } else {
                        format!("{verb} {a} ")
                    };
                    match rest {
                        [] => {
                            forms.unary.insert(prefix);
                        }
                        [second] => {
                            for b in prep(second, all) {
                                let join = if b.is_empty() {
                                    " ".into()
                                } else {
                                    format!(" {b} ")
                                };
                                forms.binary.insert((prefix.clone(), join));
                            }
                        }
                        _ => (),
                    }
                }
            }
        }
        forms
    }
}

#[derive(Default, Serialize)]
struct Witness {
    input: String,
    count: usize,
}

struct Sweep<'a> {
    prompt: &'a Snapshot,
    dispatch: Dispatch,
    machines: Vec<Machine>,
    bindings: BTreeMap<Binding, Witness>,
    phases: Vec<Value>,
}

impl Sweep<'_> {
    fn scan(
        &mut self,
        name: &str,
        total: usize,
        make: impl Fn(usize) -> String + Sync,
        mut hit: impl FnMut(usize, &Binding),
    ) -> Result<()> {
        let start = Instant::now();
        let mut counts = Counts::default();
        let mut done = 0;
        let mut last = 0;
        let workers = self.machines.len();
        let prompt = self.prompt;
        let make = &make;
        while done < total {
            let size = (total - done).min(crate::search::BATCH * workers);
            let results: Vec<_> = self
                .machines
                .par_iter_mut()
                .enumerate()
                .flat_map_iter(|(id, vm)| {
                    let watcher = &self.dispatch;
                    let range = done + size * id / workers..done + size * (id + 1) / workers;
                    range.map(move |i| probe(vm, prompt, watcher, make(i)))
                })
                .collect();
            for result in results {
                match result? {
                    ResultKind::Hit(binding) => {
                        counts.dispatch += 1;
                        hit(done, &binding);
                        let input = make(done);
                        let w = self.bindings.entry(binding).or_default();
                        if w.count == 0 || (input.len(), &input) < (w.input.len(), &w.input) {
                            w.input = input;
                        }
                        w.count += 1;
                    }
                    ResultKind::Intercepted => counts.intercepted += 1,
                    ResultKind::Line => counts.line += 1,
                    ResultKind::Key => counts.key += 1,
                    ResultKind::Quit => counts.quit += 1,
                    ResultKind::Long => counts.too_long += 1,
                    ResultKind::Fault => counts.fault += 1,
                    ResultKind::Budget => counts.budget += 1,
                }
                done += 1;
            }
            if done == total || start.elapsed().as_secs() > last {
                last = start.elapsed().as_secs();
                eprintln!(
                    "parser {name} {done}/{total}, {} dispatches, {:.0} probes/s",
                    counts.dispatch,
                    done as f64 / start.elapsed().as_secs_f64()
                );
            }
        }
        self.phases
            .push(json!({"phase":name,"probes":total,"outcomes":counts}));
        Ok(())
    }
}

// Matching unary observations do not imply equivalence in binary syntax.
fn pair_phrases<'a>(
    mode: Pairs,
    ir: &Value,
    nouns: &'a [String],
    profiles: Vec<Vec<(usize, Binding)>>,
) -> Vec<&'a str> {
    let roles: BTreeMap<_, _> = rows(&ir["dictionary"])
        .iter()
        .filter_map(|w| Some((word(w)?, w["data"][0].as_u64()?)))
        .collect();
    let signature = |phrase: &str| {
        phrase
            .split_whitespace()
            .map(|w| roles.get(w).copied())
            .collect::<Vec<_>>()
    };
    let mut seen = BTreeSet::new();
    let mut ids: Vec<_> = (0..nouns.len()).collect();
    ids.sort_unstable_by_key(|&i| (nouns[i].len(), &nouns[i]));
    ids.into_iter()
        .filter(|&i| match mode {
            Pairs::None => false,
            Pairs::All => true,
            Pairs::Profiles | Pairs::Active => {
                profiles[i]
                    .iter()
                    .any(|(_, b)| b.direct != 0 || b.indirect != 0)
                    && (mode == Pairs::Active || seen.insert((signature(&nouns[i]), &profiles[i])))
            }
        })
        .map(|i| nouns[i].as_str())
        .collect()
}

fn prompt(vm: &mut Vm, prefix: &[String]) -> Result<(State, usize)> {
    let mut inputs = prefix.iter();
    let mut enters = BTreeSet::new();
    let watch = BTreeSet::new();
    loop {
        ensure!(!vm.run(&watch)?.ended, "story ended before a line prompt");
        match (vm.asks_key(), inputs.next()) {
            (false, None) => return Ok((vm.state(), enters.len())),
            (false, Some(s)) => vm.line(s)?,
            (true, Some(s)) => {
                script::Input::key(if s.is_empty() { "enter" } else { s })?.give(vm)?
            }
            (true, None) => {
                ensure!(
                    prefix.is_empty() && enters.insert(vm.pc()),
                    "story needs a key at {:#x}, supply --from=FILE",
                    vm.pc()
                );
                vm.key("enter", 13)?;
            }
        }
    }
}

fn enumerate(game: &Arc<Game>, ir: &Value, o: &Options) -> Result<Value> {
    let dispatch = Dispatch::new(ir, game)?;
    let (prompt, startup_enters) = prompt(&mut Vm::new(game, o.seed), &o.prefix)?;
    let mut config = Game::config(o.seed);
    config.text = false;
    let mut scan = Sweep {
        dispatch,
        prompt: prompt.snapshot(),
        machines: (0..rayon::current_num_threads())
            .map(|_| Machine::new(game.program.clone(), config.clone()))
            .collect(),
        bindings: BTreeMap::new(),
        phases: vec![],
    };
    let forms = Forms::new(ir, o.aliases);
    let words: Vec<_> = forms.words.into_iter().collect();
    ensure!(!words.is_empty(), "no vocabulary");
    scan.scan("dictionary", words.len(), |i| words[i].clone(), |_, _| {})?;
    let nouns = lexicon::phrases(ir);
    let n = nouns.len();
    let unary: Vec<_> = forms.unary.into_iter().collect();
    let mut profiles = vec![vec![]; n];
    scan.scan(
        "unary",
        unary.len() * n,
        |i| format!("{}{}", unary[i / n], nouns[i % n]),
        |i, b| {
            profiles[i % n].push((i / n, *b));
        },
    )?;
    let pairs = pair_phrases(o.pairs, ir, &nouns, profiles);
    let binary: Vec<_> = forms.binary.into_iter().collect();
    let k = pairs.len();
    eprintln!("parser {} noun phrases, {} candidates for paired use", n, k);
    let total = binary
        .len()
        .checked_mul(k)
        .and_then(|v| v.checked_mul(k))
        .context("pair count overflow")?;
    scan.scan(
        "binary",
        total,
        |i| {
            let (prefix, join) = &binary[i / k / k];
            format!("{prefix}{}{join}{}", pairs[i / k % k], pairs[i % k])
        },
        |_, _| {},
    )?;
    let bindings: Vec<_> = scan
        .bindings
        .into_iter()
        .map(|(b, w)| json!({"binding":b,"input":w.input,"count":w.count}))
        .collect();
    Ok(json!({
        "story_sha256":ir["story"]["sha256"],"seed":o.seed,"prefix_length":o.prefix.len(),
        "startup_enters":startup_enters,"perform":scan.dispatch.routine,"entry":scan.dispatch.entry,
        "aliases":o.aliases,"pairs":o.pairs,"noun_phrases":n,
        "unary_templates":unary.len(),"binary_templates":binary.len(),"pair_phrases":k,
        "phases":scan.phases,"bindings":bindings
    }))
}

pub(crate) fn run(story: &[u8], args: &[String]) -> Result<Value> {
    let o = Options::parse(args)?;
    let game = Game::new(story)?;
    let ir = if let Some(path) = &o.ir {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        let recovery = dezorkify::recover_zil(game.program.story(), Default::default())
            .map_err(anyhow::Error::msg)?;
        serde_json::to_value(recovery.ir)?
    };
    enumerate(&game, &ir, &o)
}

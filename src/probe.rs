//! Parallel V3 command probes and coverage-guided prompt exploration.
use crate::{Goal, Outcome, State, Step, Vm, advance, debug, delta, frotz, machine};
use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    sync::Arc,
    time::Instant,
};

pub(crate) const BATCH: usize = 256;

#[derive(Clone, Copy)]
pub(crate) struct Objective<'a> {
    pub text: &'a str,
    pub budget: usize,
    pub track_globals: bool,
}

pub struct Probe {
    pub seed: u32,
    pub frotz: bool,
    pub pc: Option<usize>,
    pub change: Option<std::ops::Range<usize>>,
    pub depth: usize,
    pub exhaustive: bool,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            seed: 1,
            depth: 1,
            pc: None,
            change: None,
            frotz: false,
            exhaustive: false,
        }
    }
}

#[derive(Default)]
struct Coverage {
    edges: HashSet<(usize, usize)>,
    calls: BTreeSet<(usize, usize)>,
}

pub(crate) fn script(path: &str) -> Result<Vec<String>> {
    Ok(fs::read_to_string(path)?
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .collect())
}

struct Source {
    state: State,
    commands: Vec<String>,
}

impl Probe {
    fn worker(&self, story: &[u8]) -> Vm {
        let mut vm = machine(story, self.seed);
        if self.frotz {
            frotz::configure(&mut vm, self.seed);
        }
        vm
    }

    fn restore(&self, vm: &mut Vm, commands: &[String]) -> Result<State> {
        let goal = Goal::Pc(usize::MAX);
        for command in commands {
            ensure!(
                matches!(advance(vm, &goal, false)?, Outcome::Next(_)),
                "prefix ended before {command}"
            );
            vm.handle_input(command.clone());
        }
        let Outcome::Next(state) = advance(vm, &goal, false)? else {
            bail!("prefix did not reach a prompt")
        };
        Ok(state)
    }

    fn execute(
        &self,
        vm: &mut Vm,
        source: &State,
        command: &str,
        covered: &mut Coverage,
    ) -> Result<Turn> {
        vm.resume_prompt(source);
        vm.choices = Some(encrusted_heart::zmachine::Choices {
            profile: true,
            ..Default::default()
        });
        vm.handle_input(command.to_owned());
        let mut path = Vec::new();
        let mut previous = source.pc;
        let mut instructions = 0;
        let step = vm.run_until(|i| {
            instructions += 1;
            if covered.edges.insert((previous, i.addr)) {
                path.push((previous, i.addr));
            }
            previous = i.addr;
            Some(i.addr) == self.pc || instructions > 1_000_000
        })?;
        ensure!(instructions <= 1_000_000, "instruction budget exceeded");
        let hit = step.is_none()
            || self
                .change
                .as_ref()
                .is_some_and(|r| source.memory[r.clone()] != vm.debug_memory()[r.clone()]);
        let text = std::mem::take(&mut vm.ui.0);
        let state = if step == Some(Step::ReadLine) {
            vm.prompt()
        } else {
            vm.debug_checkpoint()
        };
        covered.calls.extend(vm.choices.take().unwrap().calls);
        Ok(Turn {
            instructions,
            state: Arc::new(state),
            hit,
            path,
            text,
            prompt: step == Some(Step::ReadLine),
        })
    }

    /// Evaluate commands independently from each prefix. Deeper rounds retain novel edges by default.
    pub fn search(
        &self,
        story: &[u8],
        prefixes: &[Vec<String>],
        commands: &[String],
    ) -> Result<Value> {
        self.explore(story, prefixes, commands, None)
    }

    pub(crate) fn explore(
        &self,
        story: &[u8],
        prefixes: &[Vec<String>],
        commands: &[String],
        study: Option<Objective<'_>>,
    ) -> Result<Value> {
        ensure!(
            !commands.is_empty() && self.depth > 0 && !prefixes.is_empty(),
            "expected commands, prefixes and positive depth"
        );
        ensure!(
            self.pc.is_none() || self.change.is_none(),
            "choose one predicate"
        );
        let mut frontier = Vec::new();
        for commands in prefixes {
            let state = self.restore(&mut self.worker(story), commands)?;
            if let Some(r) = &self.change {
                ensure!(
                    !r.is_empty() && r.end <= state.memory.len(),
                    "watch outside dynamic memory"
                );
            }
            frontier.push(Source {
                state,
                commands: commands.clone(),
            });
        }
        let mut workers: Vec<_> =
            (0..rayon::current_num_threads()
                .min(BATCH)
                .min(if self.depth == 1 {
                    frontier.len() * commands.len()
                } else {
                    usize::MAX
                }))
                .map(|_| (self.worker(story), Coverage::default()))
                .collect();

        let mut globals = HashSet::new();
        let base = workers[0].0.globals_base();
        let mut edges = HashSet::new();

        let mut seen = HashSet::new();
        let mut results = Vec::new();
        let mut turns = 0;
        let start = Instant::now();
        let mut executed = 0;
        let mut stop = "depth";
        'rounds: for depth in 1..=self.depth {
            let mut next = Vec::new();
            let mut jobs = frontier.len() * commands.len();
            if let Some(case) = study {
                jobs = jobs.min(case.budget - turns);
            }
            let job = |i: usize| (&frontier[i / commands.len()], &commands[i % commands.len()]);
            for first in (0..jobs).step_by(BATCH) {
                let end = jobs.min(first + BATCH);
                let chunk = (end - first).div_ceil(workers.len());
                let batches = workers
                    .par_iter_mut()
                    .enumerate()
                    .map(|(k, (vm, covered))| {
                        let at = first + k * chunk;
                        (at..end.min(at + chunk))
                            .map(|i| {
                                let (source, cmd) = job(i);
                                self.execute(vm, &source.state, cmd, covered)
                            })
                            .collect::<Result<Vec<_>>>()
                    })
                    .collect::<Result<Vec<_>>>()?;
                executed += end - first;
                for (i, turn) in (first..end).zip(batches.into_iter().flatten()) {
                    let (source, cmd) = job(i);
                    turns += 1;
                    let before = edges.len();
                    edges.extend(turn.path);
                    let fresh = edges.len() - before;
                    let hit = study.is_some_and(|case| turn.text.contains(case.text));
                    let novel = study.is_some_and(|case| case.track_globals)
                        && turn.prompt
                        && globals.insert(
                            turn.state
                                .memory
                                .get(base..base + 2 * 240)
                                .context("invalid V3 globals table")?
                                .to_vec(),
                        );
                    let keep = depth < self.depth
                        && turn.prompt
                        && (self.exhaustive || fresh > 0 || novel)
                        && seen.insert(turn.state.clone());
                    let report = hit
                        || study.is_none()
                            && (turn.hit
                                || (self.pc.is_none()
                                    && self.change.is_none()
                                    && (depth == 1 || fresh > 0 || self.exhaustive)));
                    if !keep && !report {
                        continue;
                    }
                    let mut route = source.commands.clone();
                    route.push(cmd.clone());
                    if report {
                        let changes = delta::changes(&source.state.memory, &turn.state.memory);
                        results.push(json!({"commands":route,"hit":turn.hit || hit,"prompt":turn.prompt,
                            "pc":turn.state.pc,"new_edges":fresh,"instructions":turn.instructions,"output":turn.text,
                            "objects":changes.as_ref().ok(),"object_error":changes.err().map(|e|e.to_string())}));
                    }
                    if hit {
                        stop = "goal";
                        break 'rounds;
                    }
                    if keep {
                        next.push(Source {
                            commands: route,
                            state: turn.state,
                        });
                    }
                }
                eprintln!(
                    "probe depth={depth}/{} jobs={end}/{jobs} turns={turns} {:.0} turns/s edges={}",
                    self.depth,
                    turns as f64 / start.elapsed().as_secs_f64(),
                    edges.len()
                );
            }
            frontier = next;
            if study.is_some_and(|case| turns == case.budget) {
                stop = "budget";
                break;
            }
            if frontier.is_empty() {
                if depth < self.depth {
                    stop = "frontier";
                }
                break;
            }
        }
        let calls = workers
            .into_iter()
            .flat_map(|(_, c)| c.calls)
            .collect::<BTreeSet<_>>();
        let coverage = edges.iter().map(|edge| edge.1).collect::<BTreeSet<_>>();
        let mut report = json!({"calls":calls,"story_sha256":format!("{:x}",Sha256::digest(story)),"seed":self.seed,"frotz":self.frotz,"breakpoint":self.pc,"change":self.change,"turns":turns,"edges":edges.len(),"coverage":coverage,"results":results});
        if study.is_some() {
            report["stop"] = json!(stop);
            report["executed"] = json!(executed);
        }
        Ok(report)
    }
}

struct Turn {
    instructions: usize,
    state: State,
    hit: bool,
    prompt: bool,
    path: Vec<(usize, usize)>,
    text: String,
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let mut spec = Probe::default();
    let mut commands = vec![];
    let mut prefixes = vec![];
    let mut inspect = false;
    for arg in args {
        let (key, val) = arg.split_once('=').unwrap_or((arg, ""));
        match key {
            "--seed" => spec.seed = val.parse()?,
            "--frotz" => spec.frotz = true,
            "--from" => prefixes.push(script(val)?),
            "--pc" => spec.pc = Some(usize::from_str_radix(val.trim_start_matches("0x"), 16)?),
            "--change" => {
                spec.change = Some(debug::region(
                    &spec.worker(story),
                    &val.split(':').collect::<Vec<_>>(),
                )?)
            }
            "--depth" => spec.depth = val.parse()?,
            "--all" => spec.exhaustive = true,
            "--debug-hit" => inspect = true,
            _ if arg.starts_with("--") => bail!("unknown option {arg}"),
            _ => commands.push(arg.clone()),
        }
    }

    if prefixes.is_empty() {
        prefixes.push(vec![]);
    }
    let report = spec.search(story, &prefixes, &commands)?;
    if !inspect {
        println!("{report}");
        return Ok(());
    }
    let hit = &report["results"][0];
    ensure!(hit["hit"] == true, "no matching witness");
    let (mut vm, prompt) = replay(story, &report, 0)?;
    debug::session(&mut vm, prompt)
}

pub fn replay(story: &[u8], report: &Value, index: usize) -> Result<(Vm, bool)> {
    ensure!(
        report["story_sha256"] == format!("{:x}", Sha256::digest(story)),
        "witness story mismatch"
    );
    let spec = Probe {
        seed: serde_json::from_value(report["seed"].clone())?,
        frotz: serde_json::from_value(report["frotz"].clone())?,
        pc: serde_json::from_value(report["breakpoint"].clone())?,
        change: serde_json::from_value(report["change"].clone())?,
        ..Default::default()
    };
    let hit = report["results"].get(index).context("unknown result")?;
    let route: Vec<String> = serde_json::from_value(hit["commands"].clone())?;
    let (last, prior) = route.split_last().context("missing command")?;
    let mut vm = spec.worker(story);
    let state = spec.restore(&mut vm, prior)?;
    ensure!(
        spec.change
            .as_ref()
            .is_none_or(|r| !r.is_empty() && r.end <= state.memory.len()),
        "invalid witness region"
    );
    let turn = spec.execute(&mut vm, &state, last, &mut Coverage::default())?;
    ensure!(
        turn.prompt || spec.pc.is_some(),
        "hit did not leave a resumable VM"
    );
    ensure!(
        hit["pc"] == turn.state.pc
            && hit["hit"] == turn.hit
            && hit["output"] == turn.text
            && hit["prompt"] == turn.prompt
            && hit["instructions"] == turn.instructions,
        "witness replay diverged"
    );
    vm.ui.0 = turn.text;
    eprintln!("witness={route:?}");
    Ok((vm, turn.prompt))
}

pub fn bench(story: &[u8], args: &[String]) -> Result<()> {
    let [n, commands @ ..] = args else {
        bail!("expected repetitions and commands")
    };
    let n: usize = n.parse()?;
    ensure!(
        n > 0 && !commands.is_empty(),
        "expected positive repetitions and commands"
    );
    let spec = Probe::default();
    let state = spec.restore(&mut spec.worker(story), &[])?;
    let mut workers: Vec<_> = (0..rayon::current_num_threads())
        .map(|_| spec.worker(story))
        .collect();
    let count = n.checked_mul(commands.len()).context("too many turns")?;
    for trace in [false, true] {
        let start = Instant::now();
        let threads = workers.len();
        let instructions = workers
            .par_iter_mut()
            .enumerate()
            .map(|(id, vm)| -> Result<u64> {
                let mut total = 0;
                for i in (id..count).step_by(threads) {
                    vm.resume_prompt(&state);
                    if trace {
                        vm.start_trace();
                    }
                    vm.handle_input(commands[i % commands.len()].clone());
                    let mut steps = 0;
                    ensure!(
                        vm.run_until(|_| {
                            steps += 1;
                            steps > 1_000_000
                        })?
                        .is_some(),
                        "instruction budget exceeded"
                    );
                    total += steps;
                    if trace {
                        std::hint::black_box(vm.finish_trace());
                    }
                    vm.ui.0.clear();
                }
                Ok(total)
            })
            .sum::<Result<u64>>()?;
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{}",
            json!({"trace":trace,"threads":threads,"turns":count,"seconds":seconds,"instructions":instructions,"turns_per_second":count as f64/seconds,"instructions_per_second":instructions as f64/seconds})
        );
    }
    Ok(())
}

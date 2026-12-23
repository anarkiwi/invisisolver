//! Dynamic data dependencies between executed instructions.
use crate::{Step, Vm, debug, frotz, machine, probe::script};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    time::Instant,
};

const FRAME: usize = 0x100000;

#[derive(Serialize)]
struct Event {
    id: usize,
    turn: usize,
    pc: usize,
    input: bool,
    depth: usize,
    control: Option<usize>,
    reads: Vec<(usize, Option<usize>)>,
    writes: Vec<(usize, Option<u8>)>,
}

#[derive(Default)]
struct Trace {
    events: Vec<Event>,
    writers: HashMap<usize, usize>,
}

impl Trace {
    fn drain(&mut self, vm: &Vm, dynamic: usize) {
        let Some(event) = self.events.last_mut() else {
            return;
        };
        vm.debug_events(|write, addr, len| {
            if (dynamic..FRAME).contains(&addr) {
                return;
            }
            for slot in addr..addr + len {
                if write {
                    self.writers.insert(slot, event.id);
                    event
                        .writes
                        .push((slot, vm.debug_memory().get(slot).copied()));
                } else {
                    event.reads.push((slot, self.writers.get(&slot).copied()));
                }
            }
        });
    }
    fn begin(&mut self, vm: &Vm, turn: usize, input: bool) {
        self.events.push(Event {
            id: self.events.len(),
            turn,
            pc: vm.debug_pc(),
            input,
            depth: vm.debug_depth(),
            control: None,
            reads: vec![],
            writes: vec![],
        });
    }
    fn replay(vm: &mut Vm, commands: &[String]) -> Result<Self> {
        let mut trace = Self::default();
        let dynamic = u16::from_be_bytes(vm.debug_memory()[14..16].try_into()?) as usize;
        let start = Instant::now();
        vm.start_provenance();
        for turn in 0..=commands.len() {
            if turn > 0 {
                trace.begin(vm, turn, true);
                vm.handle_input(commands[turn - 1].clone());
            }
            let base = trace.events.len();
            let step = vm.run_observed(
                |cpu| {
                    trace.drain(cpu, dynamic);
                    trace.begin(cpu, turn, false);
                    trace.events.len() - base > 1_000_000
                },
                |_| false,
            )?;
            trace.drain(vm, dynamic);
            ensure!(step.is_some(), "instruction budget exceeded");
            ensure!(
                turn == commands.len() || step == Some(Step::ReadLine),
                "story stopped at turn {turn}"
            );
            eprintln!(
                "trace turn={turn}/{} events={} {:.0} events/s",
                commands.len(),
                trace.events.len(),
                trace.events.len() as f64 / start.elapsed().as_secs_f64()
            );
        }
        vm.finish_trace();
        trace.controls(vm);
        Ok(trace)
    }
    fn controls(&mut self, vm: &Vm) {
        let mut starts = BTreeSet::new();
        let mut joins = HashMap::new();
        let mut guards: Vec<(usize, Option<usize>, usize)> = vec![];
        let mut depth = 0;
        for e in &mut self.events {
            if e.depth > depth {
                if starts.insert(e.pc) {
                    joins.extend(crate::dis::branch_joins(vm, e.pc));
                }
                if e.id > 0 {
                    guards.push((e.depth, None, e.id - 1));
                }
            }
            depth = e.depth;
            guards.retain(|&(d, join, _)| d < depth || (d == depth && join != Some(e.pc)));
            e.control = guards.last().map(|g| g.2);
            if let Some(&join) = joins.get(&e.pc) {
                if guards.last().is_some_and(|g| g.0 == depth && g.1 == join) {
                    guards.pop();
                }
                guards.push((depth, join, e.id));
            }
        }
    }
    fn backwards(&self, mut pending: Vec<usize>) -> Vec<&Event> {
        let mut ids = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if ids.insert(i) {
                pending.extend(self.events[i].control);
                pending.extend(self.events[i].reads.iter().filter_map(|r| r.1));
            }
        }
        ids.into_iter().map(|i| &self.events[i]).collect()
    }
    fn difference(&self, b: &Self) -> Value {
        let common = self
            .events
            .iter()
            .zip(&b.events)
            .take_while(|(x, y)| (x.pc, x.input) == (y.pc, y.input))
            .count();
        let diverged = common != self.events.len() || common != b.events.len();
        let first_write = self
            .events
            .iter()
            .zip(&b.events)
            .take(common)
            .position(|(x, y)| x.writes != y.writes);
        let side = |t: &Self| {
            let root = if diverged {
                common.checked_sub(1)
            } else {
                first_write
            };
            json!({"next_pc":t.events.get(common).map(|e|e.pc),"first_write":first_write.map(|i|&t.events[i]),"slice":t.backwards(root.into_iter().collect())})
        };
        json!({"common_events":common,"control_diverged":diverged,"left":side(self),"right":side(b)})
    }
}

fn options<'a>(story: &[u8], args: &'a [String]) -> Result<(Vm, Vec<&'a str>)> {
    let mut seed = 1;
    let mut rest = vec![];
    for arg in args {
        if let Some(s) = arg.strip_prefix("--seed=") {
            seed = s.parse()?;
        } else if arg != "--frotz" {
            rest.push(arg.as_str());
        }
    }
    let mut vm = machine(story, seed);
    if args.iter().any(|s| s == "--frotz") {
        frotz::configure(&mut vm, seed);
    }
    Ok((vm, rest))
}

pub fn compare(story: &[u8], args: &[String]) -> Result<()> {
    let (mut vm, rest) = options(story, args)?;
    let [a, b] = rest.as_slice() else {
        bail!("expected two command files")
    };
    let left = Trace::replay(&mut vm, &script(a)?)?;
    let right = Trace::replay(&mut options(story, args)?.0, &script(b)?)?;
    println!("{}", left.difference(&right));
    Ok(())
}

pub fn slice(story: &[u8], args: &[String]) -> Result<()> {
    let (mut vm, rest) = options(story, args)?;
    let [path, target] = rest.as_slice() else {
        bail!("expected command file and pc:HEX or memory region")
    };
    let trace = Trace::replay(&mut vm, &script(path)?)?;
    let mut roots = if let Some(pc) = target.strip_prefix("pc:") {
        let addr = usize::from_str_radix(pc.trim_start_matches("0x"), 16)?;
        vec![
            trace
                .events
                .iter()
                .rposition(|e| !e.input && e.pc == addr)
                .context("PC never executed")?,
        ]
    } else {
        debug::region(&vm, &target.split(':').collect::<Vec<_>>())?
            .filter_map(|a| trace.writers.get(&a).copied())
            .collect()
    };
    roots.sort_unstable();
    roots.dedup();
    ensure!(!roots.is_empty(), "region never written");
    println!(
        "{}",
        json!({"roots":roots,"slice":trace.backwards(roots.clone())})
    );
    Ok(())
}

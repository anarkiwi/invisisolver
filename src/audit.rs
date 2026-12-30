//! Differential replay of predictions from dezorkify's recovered V3 IR.
mod input;
mod model;
mod object;

use crate::vm::{Game, INSTRUCTIONS};
use anyhow::{Context, Result, bail, ensure};
use dezorkify::{Input, Machine, Observer, Stop};
use model::{Program, State};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    ops::Deref,
    time::Instant,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Step(u32),
    Write(usize, u8, u16),
    Call(u32, Vec<u16>),
    Leave(u32, u16),
    Branch(bool),
    Random(i16, u16),
}

#[derive(Clone)]
struct Memory {
    bytes: Vec<u8>,
    limit: usize,
    events: Vec<Event>,
    input: Vec<u8>,
}
impl Deref for Memory {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}
impl Memory {
    fn new(bytes: Vec<u8>) -> Self {
        let limit = usize::from(crate::objects::word(&bytes, 14)).min(bytes.len());
        Self {
            bytes,
            limit,
            events: vec![],
            input: vec![],
        }
    }
    fn read(&self, at: usize) -> Result<u16> {
        ensure!(at + 1 < self.len(), "word read outside memory");
        Ok(crate::objects::word(self, at))
    }
    fn byte(&mut self, at: usize, v: u8) -> Result<()> {
        ensure!(at < self.limit, "byte write outside dynamic memory");
        self.bytes[at] = v;
        self.events.push(Event::Write(at, 1, v.into()));
        Ok(())
    }
    fn word(&mut self, at: usize, v: u16) -> Result<()> {
        ensure!(at + 1 < self.limit, "word write outside dynamic memory");
        self.bytes[at..at + 2].copy_from_slice(&v.to_be_bytes());
        self.events.push(Event::Write(at, 2, v));
        Ok(())
    }
}

#[derive(Default)]
struct Actual {
    limit: usize,
    events: Vec<Event>,
    input: Vec<u8>,
}
impl Observer for Actual {
    const STEPS: bool = true;
    const MEMORY: bool = true;
    const FLOW: bool = true;
    fn step(&mut self, m: &Machine, pc: u32) -> bool {
        if self.events.is_empty() {
            self.input.extend_from_slice(&m.memory()[..self.limit]);
        }
        self.events.push(Event::Step(pc));
        true
    }
    fn write(&mut self, _: u32, at: u32, size: u8, _: u16, new: u16) {
        if !self.events.is_empty() {
            self.events.push(Event::Write(at as usize, size, new));
        }
    }
    fn branch(&mut self, _: u32, taken: bool) {
        self.events.push(Event::Branch(taken));
    }
    fn call(&mut self, _: u32, routine: u32, args: &[u16]) {
        self.events.push(Event::Call(routine, args.to_vec()));
    }
    fn leave(&mut self, _: u32, resume: u32, value: Option<u16>) {
        self.events
            .push(Event::Leave(resume, value.unwrap_or_default()));
    }
    fn random(&mut self, _: u32, range: i16, value: u16) {
        self.events.push(Event::Random(range, value));
    }
}

#[derive(Default)]
struct Coverage {
    visits: BTreeMap<u32, usize>,
    branches: BTreeMap<u32, u8>,
    calls: BTreeSet<u32>,
    events: usize,
    writes: usize,
    draws: usize,
    deaths: usize,
    forecasts: BTreeMap<u32, usize>,
}
impl Coverage {
    fn add(&mut self, events: &[Event]) {
        let mut pc = 0;
        self.events += events.len();
        for event in events {
            match *event {
                Event::Step(id) => {
                    pc = id;
                    *self.visits.entry(id).or_default() += 1;
                }
                Event::Branch(taken) => {
                    *self.branches.entry(pc).or_default() |= 1 << u8::from(taken)
                }
                Event::Call(target, _) => {
                    self.calls.insert(target);
                }
                Event::Write(..) => self.writes += 1,
                Event::Random(..) => self.draws += 1,
                _ => {}
            }
        }
    }

    fn report(&self, program: &Program, watch: &[u32]) -> Value {
        let mut unseen = BTreeMap::new();
        for (&pc, i) in &program.code {
            if !self.visits.contains_key(&pc) {
                *unseen.entry(&i.op).or_insert(0) += 1;
            }
        }
        let watched: BTreeMap<_, _> = watch
            .iter()
            .map(|pc| {
                (
                    format!("{pc:x}"),
                    json!({
                        "visits":self.visits.get(pc).copied().unwrap_or_default(),
                        "forecasts":self.forecasts.get(pc).copied().unwrap_or_default(),
                        "summary":program.summaries.get(pc)
                    }),
                )
            })
            .collect();
        json!({
            "watched": watched,
            "observed_deaths": self.deaths,
            "symbolic_sites": self.forecasts.len(),
            "symbolic_predictions": self.forecasts.values().sum::<usize>(),
            "instructions": self.visits.values().sum::<usize>(),
            "sites": self.visits.len(),
            "ir_sites": program.code.len(),
            "unvisited_by_op": unseen,
            "events": self.events,
            "writes": self.writes,
            "random": self.draws,
            "branch_sites": self.branches.len(),
            "both_outcomes": self.branches.values().filter(|&&mask|mask==3).count(),
            "called_routines": self.calls.len()
        })
    }
}

fn compare(label: &str, expected: &[u8], actual: &[u8]) -> Result<()> {
    if let Some(at) = expected.iter().zip(actual).position(|(a, b)| a != b) {
        bail!(
            "{label} at {at:#x}: predicted {}, observed {}",
            expected[at],
            actual[at]
        );
    }
    ensure!(expected.len() == actual.len(), "{label} size mismatch");
    Ok(())
}

fn check(
    program: &Program,
    state: &mut State,
    machine: &mut Machine,
    command: Option<&str>,
    coverage: &mut Coverage,
) -> Result<()> {
    state
        .predict(program, command)
        .context("prediction unavailable")?;
    if let Some(line) = command {
        machine
            .give(&Input::Line(line.into()))
            .map_err(|e| anyhow::anyhow!("VM input {e:?}"))?;
    }
    let mut actual = Actual {
        limit: state.mem.limit,
        ..Actual::default()
    };
    let stop = machine.run(&mut actual, INSTRUCTIONS);
    if crate::goal::death_banner(&machine.take_output().text) {
        coverage.deaths += 1;
    }
    for (index, pc, event) in &state.forecasts {
        let observed = actual.events.get(*index);
        ensure!(
            Some(event) == observed,
            "symbolic prediction at {pc:#x}: predicted {event:?}, observed {observed:?}"
        );
        *coverage.forecasts.entry(*pc).or_default() += 1;
    }
    compare("input memory", &state.mem.input, &actual.input)?;
    let expected = &state.mem.events;
    let mut pc = 0;
    for index in 0..expected.len().max(actual.events.len()) {
        let a = expected.get(index);
        let b = actual.events.get(index);
        ensure!(
            a == b,
            "event {index} after {pc:#x}: predicted {a:?}, observed {b:?}"
        );
        if let Some(Event::Step(id)) = a {
            pc = *id;
        }
    }
    ensure!(
        matches!(
            (state.quit, stop),
            (false, Stop::Line { .. }) | (true, Stop::Quit)
        ),
        "unexpected stop {stop:?}"
    );
    ensure!(
        state.pc == machine.pc(),
        "predicted stop at {:#x}, observed {:#x}",
        state.pc,
        machine.pc()
    );
    compare("prompt memory", &state.mem, machine.memory())?;
    ensure!(
        state.frames == machine.frames(),
        "call stack mismatch at {:#x}",
        state.pc
    );
    coverage.add(expected);
    Ok(())
}

fn replay(
    story: &[u8],
    ir: &str,
    commands: &[String],
    seed: u32,
    probes: &BTreeMap<usize, Vec<String>>,
    watch: &[u32],
) -> Result<Value> {
    let game = Game::new(story)?;
    ensure!(game.version() == 3, "expected V3 story");
    let digest = game.program.story().sha256();
    let program = Program::parse(ir, &digest)?;
    let mut machine = Machine::new(game.program.clone(), Game::config(seed));
    let mut state = State::new(machine.memory(), machine.pc(), seed);
    let mut coverage = Coverage::default();
    let mut alternatives = Coverage::default();
    let mut count = 0;
    let started = Instant::now();
    check(&program, &mut state, &mut machine, None, &mut coverage).context("opening")?;
    for (index, line) in commands.iter().enumerate() {
        let turn = index + 1;
        if let Some(lines) = probes.get(&turn) {
            let snapshot = machine.snapshot();
            for probe in lines {
                let mut fork = state.clone();
                check(
                    &program,
                    &mut fork,
                    &mut machine,
                    Some(probe),
                    &mut alternatives,
                )
                .with_context(|| format!("probe {} before command {turn}", count + 1))?;
                machine
                    .restore(&snapshot)
                    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                count += 1;
            }
        }
        check(
            &program,
            &mut state,
            &mut machine,
            Some(line),
            &mut coverage,
        )
        .with_context(|| format!("command {turn}"))?;
        if turn == 1 || turn % 50 == 0 || turn == commands.len() {
            eprintln!(
                "audit {turn}/{} {:.1} commands/s",
                commands.len(),
                turn as f64 / started.elapsed().as_secs_f64()
            );
        }
    }
    ensure!(
        probes.keys().all(|&n| (1..=commands.len()).contains(&n)),
        "probe outside command range"
    );
    Ok(
        json!({"passed":true,"story_sha256":digest,"seed":seed,"commands":commands.len(),"score":machine.score(),
        "stop_pc":format!("{:x}",state.pc),"coverage":coverage.report(&program,watch),"probes":count,
        "probe_coverage":alternatives.report(&program,watch)}),
    )
}

pub(crate) fn run(
    story: &str,
    ir: &str,
    commands: &str,
    seed: &str,
    options: &[String],
) -> Result<()> {
    let mut watch = vec![];
    let mut files = vec![];
    for option in options {
        if let Some(list) = option.strip_prefix("--watch=") {
            for pc in list.split(',') {
                watch.push(u32::from_str_radix(pc, 16)?);
            }
        } else {
            files.push(option)
        }
    }
    let probes = match files.as_slice() {
        [] => BTreeMap::new(),
        [path] => serde_json::from_str(&fs::read_to_string(path)?)?,
        _ => bail!("expected at most one probes file"),
    };
    let report = replay(
        &fs::read(story)?,
        &fs::read_to_string(ir)?,
        &fs::read_to_string(commands)?
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        seed.parse()?,
        &probes,
        &watch,
    )
    .inspect_err(|error| println!("{}", json!({"passed":false,"error":format!("{error:#}")})))?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires tests/fixtures.sh"]
    fn audit_detects_a_wrong_intermediate_write() -> Result<()> {
        let mut story = fs::read("target/puzzle.z3")?;
        let pc = usize::from(crate::objects::word(&story, 6));
        let routine = (pc + 18) & !1;
        let [hi, lo] = ((routine / 2) as u16).to_be_bytes();
        story[pc..pc + 17].copy_from_slice(&[
            0xe4, 0x0f, 0, 64, 0, 0, 0xe0, 0x1f, hi, lo, 3, 16, 0xe7, 0x7f, 7, 18, 0xba,
        ]);
        story[routine..routine + 15].copy_from_slice(&[
            1, 0, 0, 0x54, 1, 5, 17, 0x0d, 17, 8, 0x41, 17, 8, 0xc1, 0xb1,
        ]);
        let digest = Game::new(&story)?.program.story().sha256();
        let mut ir = json!({"schema":[1,4],"version":3,"story":{"sha256":digest},"routines":[
            {"id":0,"entry":pc,"locals":[],"instructions":[
                {"op":"sread","pc":pc,"next":pc+6,"operands":[{"large":64},{"large":0}]},
                {"op":"call","pc":pc+6,"next":pc+12,"operands":[{"large":routine/2},{"small":3}],"store":16},
                {"op":"random","pc":pc+12,"next":pc+16,"operands":[{"small":7}],"store":18},
                {"op":"quit","pc":pc+16,"next":pc+17,"operands":[]}
            ]},
            {"id":routine,"entry":routine+3,"locals":[0],"instructions":[
                {"op":"add","pc":routine+3,"next":routine+7,"operands":[{"variable":1},{"small":5}],"store":17},
                {"op":"store","pc":routine+7,"next":routine+10,"operands":[{"small":17},{"small":8}]},
                {"op":"je","pc":routine+10,"next":routine+14,"operands":[{"variable":17},{"small":8}],"branch":{"when":true,"to":"rtrue"}},
                {"op":"rfalse","pc":routine+14,"next":routine+15,"operands":[]}
            ]}
        ]});
        let audit = |ir: &Value| {
            replay(
                &story,
                &ir.to_string(),
                &["go".into()],
                1,
                &BTreeMap::from([(1, vec!["wait".into()])]),
                &[routine as u32],
            )
        };
        let report = audit(&ir)?;
        assert_eq!(report["score"], 8);
        assert_eq!(report["coverage"]["symbolic_predictions"], 3);
        assert_eq!(report["probe_coverage"]["random"], 1);
        ir["routines"][1]["instructions"][0]["operands"][1]["small"] = json!(6);
        assert!(format!("{:#}", audit(&ir).unwrap_err()).contains("symbolic prediction"));
        ir["routines"][1]["instructions"][0]["op"] = json!("unknown");
        assert!(format!("{:#}", audit(&ir).unwrap_err()).contains("unsupported opcode"));
        ir["story"]["sha256"] = json!("other");
        assert!(audit(&ir).is_err());
        Ok(())
    }
}

//! Concrete V3 witnesses at instruction and input boundaries.
use super::ssa::{
    self, Op,
    Value::{Global, Ref, Word},
};
use crate::{Step, Vm, delta, entry, frotz, machine};
use anyhow::{Result, ensure};
use encrusted_heart::{
    instruction::{Instruction, Opcode::*, Operand::*},
    zmachine::Choices,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

pub(super) struct Trace {
    pub calls: BTreeMap<usize, BTreeSet<usize>>,
    pub report: Value,
}

fn word(mem: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([mem[at], mem[at + 1]])
}

fn global(vm: &Vm, var: u8) -> usize {
    vm.globals_base() + 2 * usize::from(var - 16)
}

fn operands(vm: &Vm, i: &Instruction) -> [u16; 4] {
    let frame = vm.debug_frames().last().unwrap();
    let mut stack = None;
    let mut args = [0; 4];
    for (slot, op) in args.iter_mut().zip(&i.operands) {
        *slot = match *op {
            Variable(0) => stack.get_or_insert_with(|| frame.clone()).stack_pop(),
            Variable(v @ 1..=15) => frame.read_local(v - 1),
            Variable(v) => word(vm.debug_memory(), global(vm, v)),
            Large(n) => n,
            Small(n) => n.into(),
        };
    }
    args
}

#[derive(Default, Serialize)]
struct Checks {
    verified: BTreeMap<&'static str, usize>,
    verified_at: BTreeMap<usize, usize>,
    unsupported: BTreeMap<&'static str, usize>,
    mismatches: Vec<Value>,
}

#[derive(Clone, Copy, Serialize)]
enum ObjectField {
    #[serde(rename = "parent")]
    Parent,
    #[serde(untagged)]
    Attribute(u8),
}

impl ObjectField {
    fn read(self, byte: u8) -> u8 {
        match self {
            Self::Parent => byte,
            Self::Attribute(bit) => (byte >> (7 - bit % 8)) & 1,
        }
    }
}

#[derive(Serialize)]
struct Write {
    pc: usize,
    object: u8,
    field: ObjectField,
    before: u8,
    after: u8,
    callback: Option<Dispatch>,
}

struct Prediction {
    pc: usize,
    op: &'static str,
    at: usize,
    width: usize,
    expected: u16,
    object: Option<(u8, ObjectField, u8)>,
}

fn predict(vm: &Vm, i: &mut Instruction, ir: &mut ssa::Function) -> Option<Prediction> {
    let args = operands(vm, i);
    for (operand, value) in i.operands.iter_mut().zip(args) {
        *operand = Large(value);
    }
    ir.effects.clear();
    ir.defs.clear();
    ir.tests.clear();
    ir.lower(
        i,
        &mut ssa::Frame {
            locals: 0,
            values: Vec::new(),
        },
        false,
    )
    .ok()?;
    let [effect] = ir.effects.as_slice() else {
        return None;
    };
    let mem = vm.debug_memory();
    let mut object = None;
    let (at, width, expected) = match (&effect.op, effect.args.as_slice()) {
        (Op::SetAttribute | Op::ClearAttribute, &[Word(obj @ 1..=255), Word(attr @ 0..=31)]) => {
            let at = entry(mem, obj as u8) + usize::from(attr / 8);
            object = Some((obj as u8, ObjectField::Attribute(attr as u8), mem[at]));
            let mask = 128u8 >> (attr % 8);
            let value = if effect.op == Op::SetAttribute {
                mem[at] | mask
            } else {
                mem[at] & !mask
            };
            (at, 1, u16::from(value))
        }
        (Op::Move, &[Word(obj @ 1..=255), Word(_)]) | (Op::Remove, &[Word(obj @ 1..=255)]) => {
            let at = entry(mem, obj as u8) + 4;
            object = Some((obj as u8, ObjectField::Parent, mem[at]));
            (at, 1, args[1])
        }
        (Op::StoreWord | Op::StoreByte, &[Word(base), Word(index), Word(value)]) => {
            let width = if effect.op == Op::StoreWord { 2 } else { 1 };
            let addr = base.wrapping_add(index.wrapping_mul(width));
            (
                addr.into(),
                width.into(),
                if width == 1 { value & 255 } else { value },
            )
        }
        (Op::StoreGlobal(slot), &[Word(value)]) => (global(vm, *slot + 16), 2, value),
        (Op::StoreGlobal(slot), &[Ref(id)]) => {
            let def = ir.defs.get(&id)?;
            let &[Global { slot: src, .. }, Word(n)] = def.args.as_slice() else {
                return None;
            };
            let before = word(mem, global(vm, src + 16));
            let value = match def.op {
                Op::Add => before.wrapping_add(n),
                Op::Sub => before.wrapping_sub(n),
                _ => return None,
            };
            (global(vm, *slot + 16), 2, value)
        }
        _ => return None,
    };
    Some(Prediction {
        pc: i.addr,
        op: Instruction::name(i.opcode, 3),
        at,
        width,
        expected,
        object,
    })
}

impl Prediction {
    fn verify(&self, mem: &[u8], checks: &mut Checks, turn: usize) -> bool {
        let actual = if self.width == 1 {
            u16::from(mem[self.at])
        } else {
            word(mem, self.at)
        };
        if self.expected == actual {
            *checks.verified.entry(self.op).or_default() += 1;
            *checks.verified_at.entry(self.pc).or_default() += 1;
        } else {
            checks
                .mismatches
                .push(json!({"turn":turn,"pc":self.pc,"op":self.op,
                "address":self.at,"expected":self.expected,"actual":actual}));
        }
        self.expected == actual
    }
}

#[derive(Clone, Copy, Serialize)]
struct Dispatch {
    call_pc: usize,
    routine: usize,
    table_word: Option<usize>,
}

#[derive(Serialize)]
struct Counter {
    pc: usize,
    global: u8,
    before: u16,
    after: u16,
    callback: Option<Dispatch>,
    tests: Vec<Value>,
    subsequent_writes: Vec<usize>,
}

#[derive(Default)]
struct Frame {
    callback: Option<Dispatch>,
    updates: BTreeMap<u8, usize>,
}

#[derive(Default)]
struct Turn {
    ir: ssa::Function,
    tested: Vec<usize>,
    pending: Option<Prediction>,
    load: Option<(u8, usize)>,
    frames: Vec<Frame>,
    counters: Vec<Counter>,
    writes: Vec<Write>,
}

impl Turn {
    fn finish_write(&mut self, mem: &[u8], checks: &mut Checks, turn: usize) {
        let Some(effect) = self.pending.take() else {
            return;
        };
        if let Some((object, field, old)) = effect.object {
            self.writes.push(Write {
                pc: effect.pc,
                object,
                field,
                before: field.read(old),
                after: field.read(mem[effect.at]),
                callback: self.frames.iter().rev().find_map(|frame| frame.callback),
            });
        }
        if effect.verify(mem, checks, turn)
            && let Some(frame) = self.frames.last()
            && frame.callback.is_some()
        {
            for &id in frame.updates.values() {
                let counter = &mut self.counters[id];
                if !counter.tests.is_empty() && counter.pc != effect.pc {
                    counter.subsequent_writes.push(effect.pc);
                }
            }
        }
    }

    fn observe(&mut self, vm: &Vm, mut i: Instruction, checks: &mut Checks) {
        let mem = vm.debug_memory();
        for id in self.tested.drain(..) {
            let test = self.counters[id].tests.last_mut().unwrap();
            test["next_pc"] = json!(i.addr);
        }
        self.frames.resize_with(vm.debug_depth(), Frame::default);
        let frame = self.frames.last_mut().unwrap();
        let load = self.load.take();
        let pc = i.addr;
        let op = Instruction::name(i.opcode, 3);
        match i.opcode {
            VAR_224 => {
                let callback = if let Variable(var) = i.operands[0] {
                    let routine = 2 * usize::from(operands(vm, &i)[0]);
                    (routine != 0).then(|| Dispatch {
                        call_pc: pc,
                        routine,
                        table_word: load.filter(|&(dst, _)| dst == var).map(|(_, at)| at),
                    })
                } else {
                    None
                };
                self.frames.push(Frame {
                    callback,
                    ..Frame::default()
                });
            }
            OP2_15 => {
                let [base, index, ..] = operands(vm, &i);
                let addr = base.wrapping_add(index.wrapping_mul(2));
                self.load = i.store.map(|v| (v, usize::from(addr)));
            }
            OP2_1 | OP2_2 | OP2_3 | OP1_128 => {
                for operand in &i.operands {
                    if let Variable(var) = operand
                        && let Some(&id) = frame.updates.get(var)
                    {
                        let event = &mut self.counters[id];
                        if event.after == word(mem, global(vm, *var)) {
                            self.tested.push(id);
                            let args = operands(vm, &i);
                            event
                                .tests
                                .push(json!({"pc":pc,"op":op,"args":&args[..i.operands.len()]}));
                        }
                    }
                }
            }
            _ => {}
        }
        if matches!(
            i.opcode,
            OP2_11
                | OP2_12
                | OP2_13
                | OP2_14
                | OP1_137
                | OP2_4
                | OP2_5
                | OP1_133
                | OP1_134
                | VAR_225
                | VAR_226
        ) || matches!(i.store, Some(16..))
            && matches!(
                i.opcode,
                OP2_8 | OP2_9 | OP2_20 | OP2_21 | OP2_22 | OP2_23 | OP2_24 | OP1_143
            )
        {
            self.pending = predict(vm, &mut i, &mut self.ir);
        }
        let Some(effect) = &self.pending else {
            *checks.unsupported.entry(op).or_default() += 1;
            return;
        };
        if matches!(i.opcode, OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13) {
            let index = ((effect.at - vm.globals_base()) / 2) as u8;
            let frame = self.frames.last_mut().unwrap();
            if i.opcode == OP2_13 {
                frame.updates.remove(&(index + 16));
                return;
            }
            let id = self.counters.len();
            frame.updates.insert(index + 16, id);
            let after = effect.expected;
            let mut tests = Vec::new();
            if let [_, Large(limit)] = i.operands.as_slice() {
                self.tested.push(id);
                tests.push(json!({"pc":pc,"op":op,"args":[after,limit]}));
            }
            self.counters.push(Counter {
                pc,
                global: index,
                before: word(mem, effect.at),
                after,
                callback: frame.callback,
                tests,
                subsequent_writes: Vec::new(),
            });
        }
    }
}

#[derive(Default)]
struct Recorder {
    calls: super::Calls,
    timers: BTreeMap<(usize, usize, u8), BTreeSet<usize>>,
    turns: Vec<Value>,
    checks: Checks,
    instructions: usize,
}

impl Recorder {
    fn record(
        &mut self,
        vm: &mut Vm,
        turn: usize,
        command: Option<&String>,
        dynamic: usize,
    ) -> Result<bool> {
        let before = vm.debug_memory()[..dynamic].to_vec();
        vm.choices = Some(Choices {
            profile: true,
            ..Default::default()
        });
        if let Some(cmd) = command {
            vm.handle_input(cmd.clone());
        }
        let mut events = Turn::default();
        let mut count = 0;
        let stop = vm.run_observed(
            |cpu| {
                events.finish_write(cpu.debug_memory(), &mut self.checks, turn);
                count += 1;
                if count > 1_000_000 {
                    return true;
                }
                events.observe(
                    cpu,
                    cpu.decode_instruction(cpu.debug_pc()),
                    &mut self.checks,
                );
                false
            },
            |_| false,
        )?;
        ensure!(stop.is_some(), "instruction budget exceeded on turn {turn}");
        for (pc, target) in vm.choices.take().unwrap().calls {
            self.calls.entry(pc).or_default().insert(target);
        }
        for counter in &events.counters {
            if let Some(site) = counter.callback
                && !counter.tests.is_empty()
            {
                self.timers
                    .entry((site.call_pc, site.routine, counter.global))
                    .or_default()
                    .insert(turn);
            }
        }
        let after = &vm.debug_memory()[..dynamic];
        let globals = (0..240)
            .filter_map(|slot| {
                let at = vm.globals_base() + slot * 2;
                let (a, b) = (word(&before, at), word(after, at));
                (a != b).then(|| json!({"global":slot,"before":a,"after":b}))
            })
            .collect::<Vec<_>>();
        self.turns.push(
            json!({"turn":turn,"command":command,"objects":delta::changes(&before,after)?,
            "globals":globals,"counters":events.counters,"writes":events.writes,"instructions":count}),
        );
        vm.ui.0.clear();
        self.instructions += count;
        Ok(stop == Some(Step::ReadLine))
    }
}

fn footprint(dynamic: usize, events: &[(bool, usize, usize)]) -> Value {
    let mut flags = vec![0u8; dynamic];
    let mut inputs = Vec::new();
    let mut writes = Vec::new();
    for &(write, start, len) in events {
        for (at, flag) in flags.iter_mut().enumerate().skip(start).take(len) {
            if write && *flag != 2 {
                writes.push(at);
                *flag = 2;
            } else if !write && *flag == 0 {
                inputs.push(at);
                *flag = 1;
            }
        }
    }
    json!({"inputs":inputs,"writes":writes})
}

pub(super) fn collect(
    story: &[u8],
    seed: u32,
    commands: &[String],
    forks: Option<&[String]>,
    prompt_bytes: bool,
    accesses: bool,
) -> Result<Trace> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected V3 story");
    let new_vm = || {
        let mut vm = machine(story, seed);
        frotz::configure(&mut vm, seed);
        vm
    };
    let mut branch = if let Some(alts) = forks {
        ensure!(
            alts.len() == commands.len(),
            "expected one fork command per trace command"
        );
        Some((alts, new_vm(), Recorder::default()))
    } else {
        None
    };
    let mut vm = new_vm();
    let mut main = Recorder::default();
    let start = Instant::now();
    let dynamic = usize::from(word(story, 14));
    let mut previous = prompt_bytes.then(|| story[..dynamic].to_vec());
    for (turn, command) in std::iter::once(None)
        .chain(commands.iter().map(Some))
        .enumerate()
    {
        if let Some((alts, fork, recorder)) = &mut branch
            && command.is_some()
        {
            fork.resume_prompt(&vm.prompt());
            let prompt = recorder.record(fork, turn, Some(&alts[turn - 1]), dynamic)?;
            recorder.turns[turn - 1]["prompt"] = json!(prompt);
        }
        if accesses {
            vm.start_trace();
        }
        let prompt = main.record(&mut vm, turn, command, dynamic)?;
        if accesses {
            let (_, events) = vm.finish_trace();
            main.turns[turn]["accesses"] = footprint(dynamic, &events);
        }
        ensure!(
            turn == commands.len() || prompt,
            "story ended at turn {turn}"
        );
        if let Some(prev) = previous.as_mut() {
            let updates = prev
                .iter_mut()
                .zip(vm.debug_memory())
                .enumerate()
                .filter_map(|(offset, (a, b))| {
                    if a == b {
                        return None;
                    }
                    *a = *b;
                    Some((offset, *b))
                })
                .collect::<Vec<_>>();
            main.turns[turn]["bytes"] = json!(updates);
            main.turns[turn]["rng"] = json!(vm.options.rand_seed);
        }
        let instructions = main.instructions
            + branch
                .as_ref()
                .map_or(0, |(_, _, recorder)| recorder.instructions);
        eprintln!(
            "trace turn={turn}/{} instructions={instructions} {:.0} instructions/s",
            commands.len(),
            instructions as f64 / start.elapsed().as_secs_f64()
        );
    }
    let Recorder {
        calls,
        timers,
        turns,
        checks,
        ..
    } = main;
    let timers = timers
        .into_iter()
        .map(|((pc, routine, slot), turns)| {
            json!({
                "call_pc":pc,"routine":routine,"global":slot,"turns":turns
            })
        })
        .collect::<Vec<_>>();
    let indirect: BTreeMap<_, _> = calls
        .iter()
        .filter(|(pc, _)| {
            matches!(
                vm.decode_instruction(**pc).operands.first(),
                Some(Variable(_))
            )
        })
        .collect();
    let mut report = json!({"scope":"observed_transitions","seed":seed,"turns":turns,"timer_candidates":timers,"checks":checks,"indirect_calls":indirect});
    if let Some((_, _, recorder)) = branch {
        report["forks"] = Value::Array(recorder.turns);
        report["fork_checks"] = json!(recorder.checks);
    }
    Ok(Trace { calls, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_and_callbacks() -> Result<()> {
        let story = std::fs::read("target/planetfall.z3")?;
        let mut commands = vec!["get card".to_string()];
        commands.extend(vec!["wait".to_string(); 7]);
        commands.extend(["w".to_string(), "get into webbing".to_string()]);
        commands.extend(vec!["wait".to_string(); 9]);
        let trace = collect(&story, 1, &commands, None, false, false)?;
        let report = &trace.report;
        assert_eq!(report["checks"]["mismatches"], json!([]));
        assert!(report["checks"]["verified"]["insert_obj"].as_u64().unwrap() > 0);
        assert!(
            report["turns"][1]["objects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["id"] == 102 && o["parent"] == json!([240, 52]))
        );
        assert!(
            report["turns"][1]["writes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w["pc"] == 50851
                    && w["object"] == 102
                    && w["field"] == "parent"
                    && w["before"] == 240
                    && w["after"] == 52)
        );
        assert!(trace.calls[&0x5caa].contains(&0x7b24));
        assert!(
            report["timer_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["routine"] == 0x7b24 && t["global"] == 216)
        );
        let event = report["turns"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["counters"].as_array().unwrap())
            .find(|c| c["global"] == 216 && c["before"] == 0)
            .unwrap();
        assert_eq!(event["after"], 1);
        assert_eq!(event["tests"][0]["args"], json!([1, 1]));
        assert!(event["callback"]["table_word"].is_number());
        Ok(())
    }

    #[test]
    fn overwritten_writes_in_nested_dispatch() -> Result<()> {
        let mut story = std::fs::read("target/planetfall.z3")?;
        let pc = machine(&story, 1).debug_pc();
        let dispatch = (pc + 10).next_multiple_of(2);
        let helper = dispatch + 8;
        let [hi, lo] = u16::try_from(helper / 2)?.to_be_bytes();
        let slot = usize::from(word(&story, 12));
        story[slot..slot + 2].copy_from_slice(&u16::try_from(dispatch / 2)?.to_be_bytes());
        // CALL (G0), CLEAR_ATTR, QUIT
        story[pc..pc + 8].copy_from_slice(&[0xe0, 0xbf, 16, 17, 0x0c, 102, 29, 0xba]);
        story[dispatch..dispatch + 7].copy_from_slice(&[0, 0xe0, 0x3f, hi, lo, 18, 0xb0]);
        // INSERT_OBJ, REMOVE_OBJ, INSERT_OBJ, SET_ATTR, SET_ATTR, RTRUE
        story[helper..helper + 16].copy_from_slice(&[
            0, 0x0e, 102, 52, 0x99, 102, 0x0e, 102, 240, 0x0b, 102, 29, 0x0b, 102, 29, 0xb0,
        ]);
        let trace = collect(&story, 1, &[], None, false, false)?;
        let turn = &trace.report["turns"][0];
        assert_eq!(trace.report["checks"]["mismatches"], json!([]));
        let writes = turn["writes"].as_array().unwrap();
        assert_eq!(writes.len(), 6);
        for (w, (site, field, before, after)) in writes.iter().zip([
            (helper + 1, json!("parent"), 240, 52),
            (helper + 4, json!("parent"), 52, 0),
            (helper + 6, json!("parent"), 0, 240),
            (helper + 9, json!(29), 0, 1),
            (helper + 12, json!(29), 1, 1),
            (pc + 4, json!(29), 1, 0),
        ]) {
            assert_eq!(w["pc"], site);
            assert_eq!(w["object"], 102);
            assert_eq!(w["field"], field);
            assert_eq!(w["before"], before);
            assert_eq!(w["after"], after);
            if site == pc + 4 {
                assert!(w["callback"].is_null());
            } else {
                assert_eq!(w["callback"]["routine"], dispatch);
                assert_eq!(w["callback"]["call_pc"], pc);
            }
        }
        Ok(())
    }

    #[test]
    fn check_requires_the_predicted_write() -> Result<()> {
        let story = std::fs::read("target/counter.z3")?;
        let mut vm = machine(&story, 1);
        assert_eq!(vm.step()?, Step::ReadLine);
        vm.handle_input("wait".into());
        assert!(vm.run_until(|i| i.opcode == OP2_5)?.is_none());
        let mut checks = Checks::default();
        let mut ir = ssa::Function::default();
        let mut instruction = vm.decode_instruction(vm.debug_pc());
        let predicted = predict(&vm, &mut instruction, &mut ir).unwrap();
        let before = vm.debug_memory().to_vec();
        vm.handle_instruction(&vm.decode_instruction(vm.debug_pc()))?;
        predicted.verify(&before, &mut checks, 1);
        assert_eq!(checks.mismatches[0]["actual"], 0);
        assert_eq!(checks.mismatches[0]["expected"], 1);
        assert_eq!(word(vm.debug_memory(), global(&vm, 19)), 1);
        Ok(())
    }

    #[test]
    fn isolated_fork_metadata() -> Result<()> {
        let story = std::fs::read("target/planetfall.z3")?;
        let commands = vec!["wait".to_owned(); 8];
        let probes = vec!["get card".to_owned(); 8];
        assert!(collect(&story, 1, &commands, Some(&probes[..7]), false, false).is_err());
        let baseline = collect(&story, 1, &commands, None, false, false)?;
        let mut paired = collect(&story, 1, &commands, Some(&probes), false, false)?;
        let fields = paired.report.as_object_mut().unwrap();
        let checks = fields.remove("fork_checks").unwrap();
        assert_eq!(checks["mismatches"], json!([]));
        assert!(checks["verified"]["insert_obj"].as_u64().unwrap() >= 8);
        fields.remove("forks").unwrap();
        assert_eq!(baseline.calls, paired.calls);
        assert_eq!(baseline.report, paired.report);
        Ok(())
    }

    #[test]
    fn counter_expiry() -> Result<()> {
        let story = std::fs::read("target/counter.z3")?;
        let commands = vec!["wait".to_owned(); 9];
        let trace = collect(&story, 1, &commands[..8], None, false, false)?;
        let checks = &trace.report["checks"];
        assert_eq!(checks["verified"]["inc_chk"], 8);
        assert_eq!(checks["mismatches"], json!([]));
        assert!(collect(&story, 1, &commands, None, false, false).is_err());
        Ok(())
    }
}

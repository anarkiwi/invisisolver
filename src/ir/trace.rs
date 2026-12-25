//! Concrete V3 witnesses at instruction and input boundaries.
use super::control;
use super::ssa::{
    self, Edge, Op,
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
    rc::Rc,
    time::Instant,
};

pub(super) struct Trace {
    /// Write sites with the values they stored.
    pub writes: BTreeMap<usize, BTreeSet<u16>>,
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
    /// Computed variable numbers naming the stack, which the lifter excludes.
    computed_stack: BTreeMap<usize, usize>,
    /// Block entries selected by the recorded control dependences.
    paths: usize,
    mismatches: Vec<Value>,
}

struct Prediction {
    pc: usize,
    op: &'static str,
    at: usize,
    width: usize,
    expected: u16,
    field: String,
    /// Field contents before and after, as a bit for attributes.
    change: [u16; 2],
}

/// Address and length of a property's data.
fn property(mem: &[u8], object: u8, number: u16) -> Option<(usize, usize)> {
    let table = usize::from(word(mem, entry(mem, object) + 7));
    let mut at = table + 1 + 2 * usize::from(mem[table]);
    crate::grammar::properties(mem, entry(mem, object))
        .map(|(id, data)| {
            let start = at + 1;
            at = start + data.len();
            (id, start, data.len())
        })
        .find(|&(id, ..)| u16::from(id) == number)
        .map(|(_, start, len)| (start, len))
}

/// One step of a turn in execution order.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Event {
    Write {
        pc: usize,
        field: String,
        before: u16,
        after: u16,
    },
    Call {
        pc: usize,
        routine: usize,
        table_word: Option<usize>,
    },
    /// An action handler, with the action number and objects it was given.
    Action {
        pc: usize,
        routine: usize,
        action: u16,
        objects: [u16; 2],
    },
    Random {
        pc: usize,
        range: u16,
        value: u16,
    },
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
    )
    .ok()?;
    let [effect] = ir.effects.as_slice() else {
        return None;
    };
    let mem = vm.debug_memory();
    let mut bit = None;
    let (at, width, expected) = match (&effect.op, effect.args.as_slice()) {
        (Op::SetAttribute | Op::ClearAttribute, &[Word(obj @ 1..=255), Word(attr @ 0..=31)]) => {
            let at = entry(mem, obj as u8) + usize::from(attr / 8);
            let mask = 128u8 >> (attr % 8);
            bit = Some((obj, attr, mask));
            let value = if effect.op == Op::SetAttribute {
                mem[at] | mask
            } else {
                mem[at] & !mask
            };
            (at, 1, u16::from(value))
        }
        (Op::Move, &[Word(obj @ 1..=255), Word(parent)]) => (entry(mem, obj as u8) + 4, 1, parent),
        (Op::Remove, &[Word(obj @ 1..=255)]) => (entry(mem, obj as u8) + 4, 1, 0),
        (Op::StoreProperty, &[Word(obj @ 1..=255), Word(number), Word(value)]) => {
            let (at, width) = property(mem, obj as u8, number)?;
            let value = if width == 1 { value & 255 } else { value };
            (at, width.min(2), value)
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
    let read = |at: usize| match width {
        1 => mem[at].into(),
        _ => word(mem, at),
    };
    let slot = at.wrapping_sub(vm.globals_base());
    let (field, change) = match (&effect.op, bit, effect.args.as_slice()) {
        (_, Some((obj, attr, mask)), _) => (
            format!("attribute:{obj}:{attr}"),
            [read(at), expected].map(|n| u16::from(n & u16::from(mask) != 0)),
        ),
        (Op::Move | Op::Remove, _, [Word(obj), ..]) => {
            (format!("parent:{obj}"), [read(at), expected])
        }
        (Op::StoreProperty, _, [Word(obj), Word(number), _]) => {
            (format!("property:{obj}:{number}"), [read(at), expected])
        }
        (Op::StoreGlobal(_), ..) => (format!("global:{}", slot / 2), [read(at), expected]),
        _ => (format!("memory:{at}:{width}"), [read(at), expected]),
    };
    Some(Prediction {
        field,
        change,
        pc: i.addr,
        op: Instruction::name(i.opcode, 3),
        at,
        width,
        expected,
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

/// Branch outcomes in one activation of a lifted routine.
struct Path {
    function: Rc<ssa::Function>,
    outcomes: BTreeMap<usize, bool>,
    test: Option<usize>,
}

impl Path {
    fn step(&mut self, pc: usize) -> Option<bool> {
        let f = &self.function;
        if let Some(at) = self.test.take() {
            let taken = matches!(f.tests[&at].taken, Edge::Pc(to) if to == pc);
            self.outcomes.insert(at, taken == f.tests[&at].nonzero);
        }
        self.test = f.tests.contains_key(&pc).then_some(pc);
        if f.blocks.contains_key(&pc) {
            return Some(control::admits(f, pc, &self.outcomes));
        }
        (!f.blocks.values().any(|pcs| pcs.contains(&pc))).then_some(false)
    }
}

#[derive(Default)]
struct Frame {
    args: Vec<u16>,
    path: Option<Path>,
    callback: Option<Dispatch>,
    updates: BTreeMap<u8, usize>,
}

#[derive(Default)]
struct Turn {
    ir: ssa::Function,
    tested: Vec<usize>,
    pending: Option<Prediction>,
    /// A random call and the number of draws before it.
    drawn: Option<(usize, usize)>,
    load: Option<(u8, usize)>,
    frames: Vec<Frame>,
    counters: Vec<Counter>,
    events: Vec<Event>,
    /// Handler routines by action number.
    actions: Vec<usize>,
    lifted: BTreeMap<usize, Option<Rc<ssa::Function>>>,
}

impl Turn {
    fn observe(&mut self, vm: &Vm, mut i: Instruction, checks: &mut Checks) {
        let mem = vm.debug_memory();
        if let Some((pc, count)) = self.drawn.take()
            && let Some(&(_, range, value)) = vm.choices.as_ref().and_then(|c| c.draws.get(count))
        {
            self.events.push(Event::Random { pc, range, value });
        }
        for id in self.tested.drain(..) {
            let test = self.counters[id].tests.last_mut().unwrap();
            test["next_pc"] = json!(i.addr);
        }
        self.frames.resize_with(vm.debug_depth(), Frame::default);
        let frame = self.frames.last_mut().unwrap();
        let load = self.load.take();
        let pc = i.addr;
        match frame.path.as_mut().and_then(|p| p.step(pc)) {
            Some(true) => checks.paths += 1,
            Some(false) => checks
                .mismatches
                .push(json!({"pc":pc,"path":frame.path.as_ref().unwrap().outcomes})),
            None => {}
        }
        let op = Instruction::name(i.opcode, 3);
        if matches!(
            i.opcode,
            OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13 | OP1_142 | VAR_233
        ) && matches!(i.operands[0], Variable(_))
            && operands(vm, &i)[0] as u8 == 0
        {
            *checks.computed_stack.entry(pc).or_default() += 1;
        }
        match i.opcode {
            VAR_224 => {
                let base = 2 * usize::from(operands(vm, &i)[0]);
                let path = (base != 0)
                    .then(|| {
                        self.lifted
                            .entry(base)
                            .or_insert_with(|| ssa::Function::lift(vm, mem, base).ok().map(Rc::new))
                            .clone()
                    })
                    .flatten()
                    .map(|function| Path {
                        function,
                        outcomes: BTreeMap::new(),
                        test: None,
                    });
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
                if let Some(site) = callback {
                    let given = self.frames.iter().rev().find_map(|f| {
                        let &[action, ref objects @ ..] = f.args.as_slice() else {
                            return None;
                        };
                        let known = self.actions.get(usize::from(action)) == Some(&base);
                        let object = |i| objects.get(i).copied().unwrap_or(0);
                        known.then(|| (action, [object(0), object(1)]))
                    });
                    self.events.push(match given {
                        Some((action, objects)) => Event::Action {
                            pc,
                            routine: base,
                            action,
                            objects,
                        },
                        None => Event::Call {
                            pc,
                            routine: base,
                            table_word: site.table_word,
                        },
                    });
                }
                let values = operands(vm, &i);
                self.frames.push(Frame {
                    args: values[1..i.operands.len()].to_vec(),
                    path,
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
                | VAR_227
        ) || matches!(i.store, Some(16..))
            && matches!(
                i.opcode,
                OP2_8 | OP2_9 | OP2_20 | OP2_21 | OP2_22 | OP2_23 | OP2_24 | OP1_143
            )
        {
            self.pending = predict(vm, &mut i, &mut self.ir);
        }
        if i.opcode == VAR_231 {
            self.drawn = Some((pc, vm.choices.as_ref().map_or(0, |c| c.draws.len())));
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

pub(super) fn collect(story: &[u8], seed: u32, commands: &[String]) -> Result<Trace> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected V3 story");
    let mut vm = machine(story, seed);
    frotz::configure(&mut vm, seed);
    let mut calls = BTreeMap::<usize, BTreeSet<usize>>::new();
    let mut timers = BTreeMap::<(usize, usize, u8), BTreeSet<usize>>::new();
    let mut writes = BTreeMap::<usize, BTreeSet<u16>>::new();
    let mut turns = Vec::new();
    let mut checks = Checks::default();
    let mut instructions = 0usize;
    let mut lifted = BTreeMap::new();
    let start = Instant::now();
    let dynamic = usize::from(word(story, 14));
    let actions =
        crate::syntax::parse(story, vm.entries()).map_or_else(|_| Vec::new(), |t| t.actions);
    for (turn, command) in std::iter::once(None)
        .chain(commands.iter().map(Some))
        .enumerate()
    {
        let before = vm.debug_memory()[..dynamic].to_vec();
        vm.choices = Some(Choices {
            profile: true,
            ..Default::default()
        });
        if let Some(cmd) = command {
            vm.handle_input(cmd.clone());
        }
        let mut events = Turn {
            lifted: std::mem::take(&mut lifted),
            actions: actions.clone(),
            ..Turn::default()
        };
        let mut count = 0;
        let stop = vm.run_observed(
            |cpu| {
                if let Some(effect) = events.pending.take()
                    && effect.verify(cpu.debug_memory(), &mut checks, turn)
                {
                    let [before, after] = effect.change;
                    writes.entry(effect.pc).or_default().insert(after);
                    events.events.push(Event::Write {
                        pc: effect.pc,
                        field: effect.field,
                        before,
                        after,
                    });
                    let frame = events.frames.last().filter(|f| f.callback.is_some());
                    for &id in frame.iter().flat_map(|f| f.updates.values()) {
                        let counter = &mut events.counters[id];
                        if !counter.tests.is_empty() && counter.pc != effect.pc {
                            counter.subsequent_writes.push(effect.pc);
                        }
                    }
                }
                count += 1;
                if count > 1_000_000 {
                    return true;
                }
                events.observe(cpu, cpu.decode_instruction(cpu.debug_pc()), &mut checks);
                false
            },
            |_| false,
        )?;
        ensure!(stop.is_some(), "instruction budget exceeded on turn {turn}");
        ensure!(
            turn == commands.len() || stop == Some(Step::ReadLine),
            "story ended at turn {turn}"
        );
        for (pc, target) in vm.choices.take().unwrap().calls {
            calls.entry(pc).or_default().insert(target);
        }
        for counter in &events.counters {
            if let Some(site) = counter.callback
                && !counter.tests.is_empty()
            {
                timers
                    .entry((site.call_pc, site.routine, counter.global))
                    .or_default()
                    .insert(turn);
            }
        }
        lifted = std::mem::take(&mut events.lifted);
        let after = &vm.debug_memory()[..dynamic];
        let globals = (0..240)
            .filter_map(|slot| {
                let at = vm.globals_base() + slot * 2;
                let (a, b) = (word(&before, at), word(after, at));
                (a != b).then(|| json!({"global":slot,"before":a,"after":b}))
            })
            .collect::<Vec<_>>();
        turns.push(
            json!({"turn":turn,"command":command,"objects":delta::changes(&before,after)?,
            "globals":globals,"counters":events.counters,"events":events.events,"instructions":count}),
        );
        vm.ui.0.clear();
        instructions += count;
        eprintln!(
            "trace turn={turn}/{} instructions={instructions} {:.0} instructions/s",
            commands.len(),
            instructions as f64 / start.elapsed().as_secs_f64()
        );
    }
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
    let report = json!({"scope":"observed_transitions","seed":seed,"turns":turns,"timer_candidates":timers,"checks":checks,"indirect_calls":indirect});
    Ok(Trace {
        writes,
        calls,
        report,
    })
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
        let trace = collect(&story, 1, &commands)?;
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
    fn counter_expiry() -> Result<()> {
        let story = std::fs::read("target/counter.z3")?;
        let commands = vec!["wait".to_owned(); 9];
        let trace = collect(&story, 1, &commands[..8])?;
        let checks = &trace.report["checks"];
        assert_eq!(checks["verified"]["inc_chk"], 8);
        assert_eq!(checks["mismatches"], json!([]));
        assert!(collect(&story, 1, &commands).is_err());
        Ok(())
    }

    #[test]
    fn computed_variable_numbers() -> Result<()> {
        let mut story = std::fs::read("target/timed.z3")?;
        let base = story.len();
        story.extend([1, 0, 0, 0xae, 1, 0, 0xb8]);
        let mut vm = machine(&story, 1);
        let mut checks = Checks::default();
        let mut load = vm.decode_instruction(base + 3);
        assert!(matches!(load.operands[0], Variable(1)));
        assert_eq!(vm.step()?, Step::ReadLine);
        let zero = (16..=255)
            .find(|&v| word(vm.debug_memory(), global(&vm, v)) == 0)
            .unwrap();
        load.operands[0] = Variable(zero);
        Turn::default().observe(&vm, load, &mut checks);
        assert_eq!(checks.computed_stack[&(base + 3)], 1);
        Ok(())
    }

    #[test]
    fn conditional_exits_never_name_the_stack() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let commands = ["north", "north", "up", "down", "west", "east"].map(String::from);
        let checks = collect(&story, 1, &commands)?.report["checks"].clone();
        assert_eq!(checks["computed_stack"], json!({}));
        assert!(checks["paths"].as_u64().unwrap() > 1000);
        assert_eq!(checks["mismatches"], json!([]));
        Ok(())
    }
}

//! Independent V3 execution of the instruction stream in the ZIL sidecar.
mod prefix;
use super::{Event, Memory, input, object};
use crate::vm::INSTRUCTIONS;
use anyhow::{Context, Result, bail, ensure};
use dezorkify::Frame;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operand {
    Small(u8),
    Large(u16),
    Variable(u8),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Target {
    Pc(u32),
    Return(String),
}

#[derive(Deserialize)]
struct Branch {
    when: bool,
    to: Target,
}

#[derive(Deserialize)]
pub(super) struct Instruction {
    pub pc: u32,
    next: u32,
    pub op: String,
    operands: Vec<Operand>,
    store: Option<u8>,
    branch: Option<Branch>,
}

#[derive(Deserialize)]
struct Routine {
    id: u32,
    entry: u32,
    locals: Vec<u16>,
    instructions: Vec<Instruction>,
}

pub(super) struct Program {
    pub summaries: HashMap<u32, prefix::Summary>,
    routines: HashMap<u32, Routine>,
    pub code: HashMap<u32, Instruction>,
}

impl Program {
    pub fn parse(text: &str, digest: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct Story {
            sha256: String,
        }
        #[derive(Deserialize)]
        struct Ir {
            schema: [u32; 2],
            version: u8,
            story: Story,
            routines: Vec<Routine>,
        }
        let ir: Ir = serde_json::from_str(text)?;
        ensure!(
            ir.schema[0] == 1 && ir.schema[1] >= 4 && ir.version == 3 && ir.story.sha256 == digest,
            "expected schema 1.4+ V3 IR matching this story"
        );
        let mut code = HashMap::new();
        let mut routines = HashMap::new();
        for mut r in ir.routines {
            for ins in r.instructions.drain(..) {
                ensure!(
                    ins.operands.len() <= 4,
                    "too many V3 operands at {:#x}",
                    ins.pc
                );
                code.insert(ins.pc, ins);
            }
            routines.insert(r.id, r);
        }
        let summaries = routines
            .values()
            .filter_map(|r| Some((r.id, prefix::Summary::compile(r.entry, &code)?)))
            .collect();
        Ok(Self {
            code,
            routines,
            summaries,
        })
    }
}

#[derive(Clone)]
struct Draws {
    seed: u32,
    state: u32,
    cycle: Option<(u16, u16)>,
}

impl Draws {
    fn next(&mut self, range: i16) -> u16 {
        if range <= 0 {
            let n = range.unsigned_abs();
            self.cycle = (1..1000).contains(&n).then_some((n, 0));
            self.state = if n == 0 { self.seed } else { n.into() };
            return 0;
        }
        let sample = if let Some((length, position)) = &mut self.cycle {
            let n = *position;
            *position = (n + 1) % *length;
            n
        } else {
            self.state = self.state.wrapping_mul(22695477).wrapping_add(1);
            ((self.state >> 16) & 0x7fff) as u16
        };
        sample % range as u16 + 1
    }
}

#[derive(Clone)]
pub(super) struct State {
    pub mem: Memory,
    pub forecasts: Vec<(usize, u32, Event)>,
    pub pc: u32,
    pub frames: Vec<Frame>,
    pub quit: bool,
    read: Option<(u16, u16, u32)>,
    globals: usize,
    rng: Draws,
}

impl State {
    pub fn new(mem: &[u8], pc: u32, seed: u32) -> Self {
        let seed = seed.max(1);
        Self {
            forecasts: vec![],
            mem: Memory::new(mem.to_vec()),
            pc,
            globals: crate::objects::globals(mem),
            frames: vec![Frame {
                routine: 0,
                resume: 0,
                arguments: 0,
                locals: vec![],
                stack: vec![],
                store: None,
            }],
            rng: Draws {
                seed,
                state: seed,
                cycle: None,
            },
            read: None,
            quit: false,
        }
    }

    fn frame(&mut self) -> &mut Frame {
        self.frames.last_mut().unwrap()
    }

    fn get(&mut self, var: u8, pop: bool) -> Result<u16> {
        match var {
            0 if pop => self.frame().stack.pop().context("empty stack"),
            0 => self.frame().stack.last().copied().context("empty stack"),
            1..16 => self
                .frame()
                .locals
                .get(usize::from(var - 1))
                .copied()
                .context("unknown local"),
            _ => self.mem.read(self.globals + 2 * usize::from(var - 16)),
        }
    }

    fn set(&mut self, var: u8, value: u16, push: bool) -> Result<()> {
        match var {
            0 if push => self.frame().stack.push(value),
            0 => *self.frame().stack.last_mut().context("empty stack")? = value,
            1..16 => {
                *self
                    .frame()
                    .locals
                    .get_mut(usize::from(var - 1))
                    .context("unknown local")? = value
            }
            _ => self
                .mem
                .word(self.globals + 2 * usize::from(var - 16), value)?,
        }
        Ok(())
    }

    fn leave(&mut self, value: u16) -> Result<()> {
        ensure!(self.frames.len() > 1, "return from root");
        let last = self.frames.pop().unwrap();
        if let Some(var) = last.store {
            self.set(var, value, true)?;
        }
        self.mem.events.push(Event::Leave(last.resume, value));
        self.pc = last.resume;
        Ok(())
    }

    pub fn predict(&mut self, program: &Program, command: Option<&str>) -> Result<()> {
        self.mem.events.clear();
        self.forecasts.clear();
        if let Some(line) = command {
            let (text, parse, next) = self.read.take().context("no pending input")?;
            input::line(&mut self.mem.bytes, text, parse, line)?;
            self.pc = next;
        }
        self.mem.input.clear();
        self.mem
            .input
            .extend_from_slice(&self.mem.bytes[..self.mem.limit]);
        for _ in 0..INSTRUCTIONS {
            let pc = self.pc;
            let i = program
                .code
                .get(&pc)
                .with_context(|| format!("missing IR at {pc:#x}"))?;
            self.mem.events.push(Event::Step(pc));
            self.execute(program, i)
                .with_context(|| format!("{pc:#x} {}", i.op))?;
            if self.quit || self.read.is_some() {
                return Ok(());
            }
        }
        bail!("prediction exceeded instruction budget")
    }

    fn execute(&mut self, program: &Program, i: &Instruction) -> Result<()> {
        let mut args = [0; 4];
        for (slot, operand) in args.iter_mut().zip(&i.operands) {
            *slot = match *operand {
                Operand::Small(v) => u16::from(v),
                Operand::Large(v) => v,
                Operand::Variable(v) => self.get(v, true)?,
            };
        }
        let [a, b, c, _] = args;
        let op = i.op.as_str();
        self.pc = i.next;
        let result = match op {
            "sread" => {
                self.read = Some((a, b, i.next));
                self.pc = i.pc;
                return Ok(());
            }
            "quit" => {
                self.quit = true;
                self.pc = i.pc;
                return Ok(());
            }
            "call" if a != 0 => {
                let id = u32::from(a) * 2;
                let callee = program
                    .routines
                    .get(&id)
                    .with_context(|| format!("unresolved call to {id:#x}"))?;
                let params = &args[1..i.operands.len()];
                let mut locals = callee.locals.clone();
                for (target, value) in locals.iter_mut().zip(params) {
                    *target = *value;
                }
                self.frames.push(Frame {
                    routine: id,
                    locals,
                    stack: vec![],
                    arguments: params.len() as u8,
                    store: i.store,
                    resume: i.next,
                });
                self.mem.events.push(Event::Call(id, params.to_vec()));
                self.pc = callee.entry;
                if let Some(summary) = program.summaries.get(&id) {
                    summary.forecast(self)?;
                }
                return Ok(());
            }
            "call" => 0,
            "ret" => return self.leave(a),
            "rfalse" => return self.leave(0),
            "rtrue" | "print_ret" => return self.leave(1),
            "ret_popped" => {
                let v = self.get(0, true)?;
                return self.leave(v);
            }
            "jump" => {
                self.pc = i.next.wrapping_add_signed(i32::from(a as i16) - 2);
                return Ok(());
            }
            "inc" | "inc_chk" | "dec" | "dec_chk" => {
                let inc = op.starts_with("inc");
                let v = self
                    .get(a as u8, false)?
                    .wrapping_add_signed(if inc { 1 } else { -1 });
                self.set(a as u8, v, false)?;
                u16::from(if inc {
                    (v as i16) > b as i16
                } else {
                    (v as i16) < b as i16
                })
            }
            "push" => return self.set(0, a, true),
            "pop" => {
                self.get(0, true)?;
                return Ok(());
            }
            "pull" => {
                let v = self.get(0, true)?;
                return self.set(a as u8, v, false);
            }
            "load" => self.get(a as u8, false)?,
            "store" => return self.set(a as u8, b, false),
            "loadb" => u16::from(
                *self
                    .mem
                    .get(usize::from(a.wrapping_add(b)))
                    .context("byte read")?,
            ),
            "loadw" => self
                .mem
                .read(usize::from(a.wrapping_add(b.wrapping_mul(2))))?,
            "storeb" => return self.mem.byte(usize::from(a.wrapping_add(b)), c as u8),
            "storew" => {
                return self
                    .mem
                    .word(usize::from(a.wrapping_add(b.wrapping_mul(2))), c);
            }
            "random" => {
                let value = self.rng.next(a as i16);
                self.mem.events.push(Event::Random(a as i16, value));
                value
            }
            "print" | "print_obj" | "print_addr" | "print_paddr" | "print_char" | "print_num"
            | "new_line" | "nop" | "show_status" => return Ok(()),
            "get_parent" | "get_child" | "get_sibling" | "jin" | "test_attr" | "set_attr"
            | "clear_attr" | "insert_obj" | "remove_obj" | "put_prop" | "get_prop"
            | "get_prop_addr" | "get_prop_len" | "get_next_prop" => {
                object::execute(&mut self.mem, op, a, b, c)?
            }
            _ => pure(op, i.operands.len())
                .with_context(|| format!("unsupported opcode {op} or operand count"))?(
                &args[..i.operands.len()],
            )?,
        };
        if let Some(var) = i.store {
            self.set(var, result, true)?;
        }
        if let Some(branch) = &i.branch {
            let taken = (result != 0) == branch.when;
            self.mem.events.push(Event::Branch(taken));
            if taken {
                match &branch.to {
                    Target::Pc(pc) => self.pc = *pc,
                    Target::Return(name) => match name.as_str() {
                        "rtrue" => return self.leave(1),
                        "rfalse" => return self.leave(0),
                        _ => bail!("invalid target {name}"),
                    },
                }
            }
        }
        Ok(())
    }
}

type Operator = fn(&[u16]) -> Result<u16>;

fn pure(op: &str, arity: usize) -> Option<Operator> {
    Some(match (op, arity) {
        ("jz", 1) => |v| Ok(u16::from(v[0] == 0)),
        ("je", 2..=4) => |v| Ok(u16::from(v[1..].contains(&v[0]))),
        ("jg", 2) => |v| Ok(u16::from((v[0] as i16) > v[1] as i16)),
        ("jl", 2) => |v| Ok(u16::from((v[0] as i16) < v[1] as i16)),
        ("test", 2) => |v| Ok(u16::from(v[0] & v[1] == v[1])),
        ("and", 2) => |v| Ok(v[0] & v[1]),
        ("or", 2) => |v| Ok(v[0] | v[1]),
        ("not", 1) => |v| Ok(!v[0]),
        ("add", 2) => |v| Ok(v[0].wrapping_add(v[1])),
        ("sub", 2) => |v| Ok(v[0].wrapping_sub(v[1])),
        ("mul", 2) => |v| Ok(v[0].wrapping_mul(v[1])),
        ("div", 2) => |v| {
            ensure!(v[1] != 0, "zero divisor");
            Ok((v[0] as i16).wrapping_div(v[1] as i16) as u16)
        },
        ("mod", 2) => |v| {
            ensure!(v[1] != 0, "zero divisor");
            Ok((v[0] as i16).wrapping_rem(v[1] as i16) as u16)
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn signed_arithmetic_and_bit_tests() -> Result<()> {
        for (name, args, expected) in [
            ("add", [65535, 1], 0),
            ("sub", [0, 2], 65534),
            ("mul", [32768, 2], 0),
            ("div", [65529, 2], 65533),
            ("mod", [65529, 2], 65535),
            ("jl", [65535, 0], 1),
            ("jg", [32767, 32768], 1),
            ("and", [10, 6], 2),
            ("or", [10, 6], 14),
            ("test", [10, 6], 0),
        ] {
            assert_eq!(pure(name, 2).unwrap()(&args)?, expected, "{name}");
        }
        assert_eq!(pure("not", 1).unwrap()(&[1])?, 65534);
        assert_eq!(pure("je", 4).unwrap()(&[4, 3, 2, 4])?, 1);
        assert!(pure("div", 2).unwrap()(&[1, 0]).is_err());
        Ok(())
    }

    #[test]
    fn stack_references_memory_and_indirect_updates() -> Result<()> {
        let mut bytes = [0; 256];
        bytes[13] = 64;
        bytes[14] = 1;
        let mut state = State::new(&bytes, 0, 1);
        let program = Program {
            code: HashMap::new(),
            routines: HashMap::new(),
            summaries: HashMap::new(),
        };
        let mut execute = |op: &str, operands: Value, store: Option<u8>| {
            let ins = serde_json::from_value(
                json!({"pc":0,"next":42,"op":op,"operands":operands,"store":store}),
            )?;
            state.execute(&program, &ins)
        };
        execute("push", json!([{"small":6}]), None)?;
        execute("inc", json!([{"small":0}]), None)?;
        execute("load", json!([{"small":0}]), Some(0))?;
        execute("pull", json!([{"small":16}]), None)?;
        execute("dec", json!([{"small":16}]), None)?;
        execute(
            "storew",
            json!([{"small":100},{"small":1},{"variable":0}]),
            None,
        )?;
        execute(
            "storeb",
            json!([{"small":100},{"small":2},{"variable":16}]),
            None,
        )?;
        execute("loadw", json!([{"small":102},{"small":0}]), Some(17))?;
        execute("loadb", json!([{"small":100},{"small":3}]), Some(0))?;
        execute("pop", json!([]), None)?;
        execute("jump", json!([{"large":65535}]), None)?;
        assert_eq!(state.pc, 39);
        assert_eq!(&state.mem[64..68], &[0, 6, 6, 7]);
        assert!(state.frame().stack.is_empty());
        assert_eq!(state.mem.events.last(), Some(&Event::Write(66, 2, 0x607)));
        Ok(())
    }

    #[test]
    fn predictable_random_cycle_and_reset() {
        let mut rng = Draws {
            seed: 1,
            state: 1,
            cycle: None,
        };
        assert_eq!(rng.next(-3), 0);
        assert_eq!(
            [rng.next(5), rng.next(5), rng.next(5), rng.next(5)],
            [1, 2, 3, 1]
        );
        assert_eq!(rng.next(0), 0);
        assert_eq!(rng.next(1000), 347);
    }
}

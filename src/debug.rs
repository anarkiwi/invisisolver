use crate::{Goal, Outcome, Prompt, Step, Vm, bootstrap, entry, machine};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeSet, HashMap},
    io::{self, BufRead, IsTerminal, Write},
    ops::Range,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stop {
    Ready,
    Input,
    End,
}

#[derive(Default)]
struct Debugger {
    breaks: BTreeSet<usize>,
    watches: Vec<(bool, Range<usize>)>,
    outputs: Vec<String>,
    opcodes: BTreeSet<String>,
    origin: Option<(Prompt, usize)>,
    steps: usize,
    saves: HashMap<String, (Prompt, Stop, String)>,
}

fn number(s: &str) -> Result<usize> {
    Ok(match s.strip_prefix("0x") {
        Some(hex) => usize::from_str_radix(hex, 16)?,
        None => s.parse()?,
    })
}

pub(crate) fn region(vm: &Vm, args: &[&str]) -> Result<Range<usize>> {
    let mem = vm.debug_memory();
    let (start, len) = match args {
        ["memory", addr, rest @ ..] if rest.len() <= 1 => (
            number(addr)?,
            rest.first().map(|s| number(s)).transpose()?.unwrap_or(1),
        ),
        ["global", n] => {
            let index = number(n)?;
            ensure!(index < 240, "global outside 0..240");
            (vm.globals_base() + 2 * index, 2)
        }
        [kind @ ("parent" | "object"), n] => {
            let id = u8::try_from(number(n)?)?;
            ensure!(id != 0, "null object");
            let base = entry(mem, id);
            if *kind == "parent" {
                (base + 4, 1)
            } else {
                (base, 9)
            }
        }
        _ => bail!("expected memory ADDR [LEN], global INDEX, parent ID or object ID"),
    };
    ensure!(
        len > 0 && start < mem.len() && len <= mem.len() - start,
        "invalid range"
    );
    Ok(start..start + len)
}

impl Debugger {
    fn execute(&mut self, vm: &mut Vm, command: &str, input: Option<&str>) -> Result<Stop> {
        let start = vm.ui.0.len();
        let mut printed = start;
        let mut first = input.is_none();
        let depth = vm.debug_depth();
        let mut previous = vm.debug_pc();
        let mut count = 0;
        if !self.watches.is_empty() {
            vm.start_trace();
        }
        if let Some(text) = input {
            vm.handle_input(text.to_owned());
        }
        if self.origin.is_none() || input.is_some() {
            self.origin = Some((vm.debug_checkpoint(), vm.ui.0.len()));
            self.steps = 0;
        }
        let mut opcode_stop = false;
        let step = vm.run_observed(
            |cpu| {
                let mut hit = false;
                cpu.debug_events(|write, addr, len| {
                    if self
                        .watches
                        .iter()
                        .any(|(w, r)| write == *w && addr < r.end && r.start < addr + len)
                    {
                        println!(
                            "watch pc={previous:#x} {} {addr:#x} len={len}",
                            if write { "write" } else { "read" }
                        );
                        hit = true;
                    }
                });
                if cpu.ui.0.len() > printed {
                    if self.outputs.iter().any(|text| {
                        cpu.ui
                            .0
                            .as_bytes()
                            .windows(text.len())
                            .skip((printed + 1).saturating_sub(text.len()))
                            .any(|w| w == text.as_bytes())
                    }) {
                        println!("output pc={previous:#x}");
                        hit = true;
                    }
                    printed = cpu.ui.0.len();
                }
                let pc = cpu.debug_pc();
                if hit
                    || count >= 1_000_000
                    || ((count > 0 || input.is_some())
                        && (self.breaks.contains(&pc)
                            || match command {
                                "step" => true,
                                "next" => cpu.debug_depth() <= depth,
                                "finish" => cpu.debug_depth() < depth,
                                _ => false,
                            }))
                {
                    return true;
                }
                previous = pc;
                count += 1;
                false
            },
            |i| {
                opcode_stop = !std::mem::take(&mut first)
                    && !self.opcodes.is_empty()
                    && self
                        .opcodes
                        .contains(encrusted_heart::instruction::Instruction::name(i.opcode, 3));
                opcode_stop
            },
        )?;
        if !self.watches.is_empty() {
            vm.finish_trace();
        }
        self.steps += count - usize::from(opcode_stop);
        print!("{}", &vm.ui.0[start..]);
        if count == 1_000_000 && step.is_none() {
            eprintln!("instruction budget reached");
        }
        Ok(match step {
            None => Stop::Ready,
            Some(Step::ReadLine) => Stop::Input,
            Some(other) => {
                println!("halt {other:?}");
                Stop::End
            }
        })
    }

    fn command(&mut self, vm: &mut Vm, state: &mut Stop, line: &str) -> Result<()> {
        let words = line.split_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            [cmd @ ("continue" | "step" | "next" | "finish")] => {
                ensure!(*state == Stop::Ready, "cannot execute at {state:?}");
                *state = self.execute(vm, cmd, None)?;
            }
            ["back"] => {
                ensure!(self.steps > 0, "at start of replay window");
                let (origin, len) = self.origin.as_ref().context("no replay window")?;
                vm.debug_restore(origin, false);
                vm.ui.0.truncate(*len);
                self.steps -= 1;
                let mut n = 0;
                ensure!(
                    vm.run_until(|_| {
                        n += 1;
                        n > self.steps
                    })?
                    .is_none(),
                    "unexpected stop during replay"
                );
                *state = Stop::Ready;
            }
            ["disasm", addr] => {
                let pc = region(vm, &["memory", addr])?.start;
                println!("{}", crate::dis::listing(&vm.decode_instruction(pc)));
            }
            ["input", ..] => {
                ensure!(*state == Stop::Input, "not at input");
                *state = self.execute(vm, "continue", Some(line[5..].trim_start()))?;
            }
            ["break", "routine", addr] => {
                let base = region(vm, &["memory", addr])?.start;
                let pc = crate::dis::entry_pc(vm.debug_memory(), base);
                ensure!(
                    vm.debug_memory()[base] <= 15 && pc < vm.debug_memory().len(),
                    "invalid routine header"
                );
                self.breaks.insert(pc);
            }
            ["break", "opcode", name] => {
                self.opcodes.insert(name.to_ascii_lowercase());
            }
            ["break", "output", _, ..] => {
                self.outputs
                    .push(line[5..].trim_start()[6..].trim_start().to_owned());
            }
            ["break", addr] => {
                self.breaks.insert(region(vm, &["memory", addr])?.start);
            }
            [mode @ ("watch" | "read"), spec @ ..] => {
                self.watches.push((*mode == "watch", region(vm, spec)?))
            }
            ["clear"] => {
                self.watches.clear();
                self.breaks.clear();
                self.opcodes.clear();
                self.outputs.clear();
            }
            ["checkpoint", name] => {
                self.saves.insert(
                    name.to_string(),
                    (vm.debug_checkpoint(), *state, vm.ui.0.clone()),
                );
            }
            [op @ ("restore" | "diff"), name] => {
                let (p, saved, text) = self.saves.get(*name).context("unknown checkpoint")?;
                if *op == "restore" {
                    vm.debug_restore(p, *saved == Stop::Input);
                    vm.ui.0.clone_from(text);
                    *state = *saved;
                    self.origin = None;
                    self.steps = 0;
                } else {
                    for (addr, (a, b)) in p.memory.iter().zip(vm.debug_memory()).enumerate() {
                        if a != b {
                            println!("{addr:#x} {a:02x} -> {b:02x}");
                        }
                    }
                }
            }
            ["output"] => println!("{}", vm.ui.0),
            ["registers"] => println!("depth={} {:?}", vm.debug_depth(), vm.debug_frames().last()),
            ["backtrace"] => {
                for frame in vm.debug_frames().iter().rev() {
                    println!("{frame:?}");
                }
            }
            ["memory" | "object" | "global" | "parent", ..] => {
                let r = region(vm, &words)?;
                let bytes = &vm.debug_memory()[r.clone()];
                println!("{:#x} {bytes:02x?}", r.start);
                match words[0] {
                    "global" => println!("value={}", u16::from_be_bytes(bytes.try_into()?)),
                    "object" => println!(
                        "parent={} sibling={} child={}",
                        bytes[4], bytes[5], bytes[6]
                    ),
                    _ => {}
                }
            }
            _ => bail!("unknown debugger command {line}"),
        }
        Ok(())
    }
}

pub(crate) fn session(vm: &mut Vm, at_prompt: bool) -> Result<()> {
    interpret(vm, at_prompt, io::stdin().lock(), io::stdin().is_terminal())
}

fn interpret(vm: &mut Vm, at_prompt: bool, source: impl BufRead, tty: bool) -> Result<()> {
    let mut debugger = Debugger::default();
    let mut state = if at_prompt { Stop::Input } else { Stop::Ready };
    let mut lines = source.lines();
    loop {
        let pc = vm.debug_pc();
        println!(
            "{state:?} {pc:#x} {}",
            crate::dis::listing(&vm.decode_instruction(pc))
        );
        if tty {
            print!("zdbg> ");
            io::stdout().flush()?;
        }
        let Some(line) = lines.next() else { break };
        let line = line?;
        match line.trim() {
            "quit" => break,
            "" => continue,
            cmd => {
                if let Err(e) = debugger.command(vm, &mut state, cmd) {
                    if !tty {
                        return Err(e);
                    }
                    eprintln!("{e}");
                }
            }
        }
    }
    Ok(())
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let mut seed = None;
    let mut witness = None;
    let mut result = None;
    let mut prefix = None;
    let mut script = None;
    let mut frotz = false;
    for arg in args {
        if let Some(s) = arg.strip_prefix("--seed=") {
            seed = Some(s.parse()?);
        } else if let Some(s) = arg.strip_prefix("--witness=") {
            witness = Some(s);
        } else if let Some(s) = arg.strip_prefix("--result=") {
            result = Some(s.parse()?);
        } else if let Some(s) = arg.strip_prefix("--from=") {
            prefix = Some(s);
        } else if let Some(s) = arg.strip_prefix("--script=") {
            script = Some(s);
        } else if arg == "--frotz" {
            frotz = true;
        } else {
            bail!("unknown debugger option {arg}")
        }
    }
    let (mut vm, at_prompt) = if let Some(path) = witness {
        ensure!(
            prefix.is_none() && seed.is_none() && !frotz,
            "witness supplies prefix and RNG"
        );
        crate::probe::replay(
            story,
            &serde_json::from_slice(&std::fs::read(path)?)?,
            result.unwrap_or(0),
        )?
    } else {
        ensure!(result.is_none(), "--result requires --witness");
        let seed = seed.unwrap_or(1);
        let mut vm = machine(story, seed);
        if frotz {
            crate::frotz::configure(&mut vm, seed);
        }
        if prefix.is_some() {
            ensure!(
                matches!(
                    bootstrap(&mut vm, &Goal::Pc(usize::MAX), prefix, false)?,
                    Outcome::Next(_)
                ),
                "prefix ended game"
            );
        }
        (vm, prefix.is_some())
    };
    if let Some(path) = script {
        return interpret(
            &mut vm,
            at_prompt,
            io::BufReader::new(std::fs::File::open(path)?),
            false,
        );
    }
    session(&mut vm, at_prompt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires fixtures"]
    fn return_to_stack() -> Result<()> {
        let mut story = std::fs::read("target/counter.z3")?;
        let pc = machine(&story, 1).debug_pc();
        let base = (pc + 10).next_multiple_of(2);
        let [hi, lo] = u16::try_from(base / 2)?.to_be_bytes();
        let call_pull_quit = [0xe0, 0x3f, hi, lo, 0, 0xe9, 0x7f, 19, 0xba];
        let push_local_ret_popped = [1, 0, 42, 0xe8, 0xbf, 1, 0xb8];
        story[pc..pc + call_pull_quit.len()].copy_from_slice(&call_pull_quit);
        story[base..base + push_local_ret_popped.len()].copy_from_slice(&push_local_ret_popped);
        let mut vm = machine(&story, 1);
        let caller = 0x100000 + (vm.debug_depth() << 16);
        let callee = caller + 65536;
        let mut debugger = Debugger::default();
        let mut state = Stop::Ready;
        debugger.command(&mut vm, &mut state, &format!("break routine {base}"))?;
        debugger.command(&mut vm, &mut state, "continue")?;
        assert_eq!(vm.debug_pc(), base + 3);
        debugger.command(&mut vm, &mut state, "finish")?;
        assert_eq!(vm.debug_pc(), pc + 5);
        let mut vm = machine(&story, 1);
        vm.start_provenance();
        assert_eq!(vm.step().unwrap(), Step::Done);
        let (_, events) = vm.finish_trace();
        let slots: Vec<_> = events
            .into_iter()
            .filter(|(_, a, _)| *a >= caller)
            .collect();
        assert_eq!(
            slots,
            [
                (true, callee, 1),
                (false, callee, 1),
                (true, callee + 16, 1),
                (false, callee + 16, 1),
                (true, caller + 16, 1),
                (false, caller + 16, 1)
            ]
        );
        assert_eq!(vm.debug_memory()[region(&vm, &["global", "3"])?], [0, 42]);
        Ok(())
    }
    #[test]
    #[ignore = "requires fixtures"]
    fn scripted() -> Result<()> {
        let story = std::fs::read("target/counter.z3")?;
        let mut prefix = tempfile::NamedTempFile::new()?;
        let mut script = tempfile::NamedTempFile::new()?;
        writeln!(prefix, "wait")?;
        writeln!(
            script,
            "read global 3\ninput wait\nstep\nclear\nnext\nfinish\nquit"
        )?;
        let args = [
            "--seed=16".into(),
            "--frotz".into(),
            format!("--from={}", prefix.path().display()),
            format!("--script={}", script.path().display()),
        ];
        run(&story, &args)?;
        writeln!(std::fs::File::create(script.path())?, "step")?;
        assert!(run(&story, &args).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires fixtures"]
    fn resume_and_watch() -> Result<()> {
        let mut vm = machine(&std::fs::read("target/counter.z3")?, 1);
        let mut d = Debugger::default();
        let mut s = Stop::Ready;
        let initial = vm.debug_pc();
        for cmd in ["checkpoint boot", "step", "registers", "backtrace"] {
            d.command(&mut vm, &mut s, cmd)?;
        }
        let target = vm.debug_pc();
        d.command(&mut vm, &mut s, "back")?;
        assert_eq!(vm.debug_pc(), initial);
        assert!(d.command(&mut vm, &mut s, "back").is_err());
        d.command(&mut vm, &mut s, "step")?;
        assert_eq!(vm.debug_pc(), target);
        assert_ne!(initial, target);
        d.command(&mut vm, &mut s, "restore boot")?;
        d.command(&mut vm, &mut s, &format!("break {target:#x}"))?;
        d.command(&mut vm, &mut s, "continue")?;
        assert_eq!(target, vm.debug_pc());
        for cmd in [
            "clear",
            "continue",
            "checkpoint start",
            "watch global 3",
            "input wait",
        ] {
            d.command(&mut vm, &mut s, cmd)?;
        }
        assert_eq!(s, Stop::Ready);
        let ticks = region(&vm, &["global", "3"])?;
        assert_eq!(vm.debug_memory()[ticks.clone()], [0, 1]);
        let after = vm.debug_checkpoint();
        for cmd in [
            "diff start",
            "global 3",
            "object 1",
            "parent 1",
            "memory 0x6 2",
            "restore start",
        ] {
            d.command(&mut vm, &mut s, cmd)?;
        }
        assert_eq!(vm.debug_memory()[ticks], [0, 0]);
        d.command(&mut vm, &mut s, "input wait")?;
        assert_eq!(after, vm.debug_checkpoint());
        assert!(d.command(&mut vm, &mut s, "global 240").is_err());
        for cmd in [
            "restore start",
            "clear",
            "break opcode inc_chk",
            "input wait",
        ] {
            d.command(&mut vm, &mut s, cmd)?;
        }
        assert_eq!(
            vm.decode_instruction(vm.debug_pc()).opcode,
            crate::Opcode::OP2_5
        );
        for cmd in ["break output Tick.", "continue", "output"] {
            d.command(&mut vm, &mut s, cmd)?;
        }
        assert_eq!(s, Stop::Ready);
        assert!(vm.ui.0.contains("Tick."));
        d.command(&mut vm, &mut s, "restore start")?;
        assert!(!vm.ui.0.contains("Tick."));
        Ok(())
    }
}

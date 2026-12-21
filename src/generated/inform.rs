//! Independent Inform 6 storage layouts for the same guarded assignments.
use super::{Facts, Game};
use crate::{Vm, entry, novelty::World};
use anyhow::{Context, Result, ensure};
use rand::{SeedableRng, rngs::StdRng, seq::SliceRandom};
use std::{fmt::Write, fs, path::Path, process::Command};

pub(super) struct Layout {
    pub words: Vec<String>,
    objects: bool,
    order: Vec<usize>,
}
impl Layout {
    pub fn new(seed: u64, count: usize, objects: bool) -> Self {
        let mut rng = StdRng::seed_from_u64(seed ^ if objects { 0x8000_0000_0000_0000 } else { 0 });
        let mut words: Vec<String> = (0..count)
            .map(|i| {
                format!(
                    "op{}{}",
                    (b'a' + (i / 26) as u8) as char,
                    (b'a' + (i % 26) as u8) as char
                )
            })
            .collect();
        words.shuffle(&mut rng);
        let mut order: Vec<_> = (0..count).collect();
        order.shuffle(&mut rng);
        Self {
            words,
            objects,
            order,
        }
    }
    fn condition(&self, facts: &Facts) -> String {
        facts
            .iter()
            .map(|&(v, x)| match (self.objects, v) {
                (true, 0) => format!("location == R{x}"),
                (true, 1) => format!("parent(Token) == R{x}"),
                (true, _) => format!("S{v} {} marked", if x == 1 { "has" } else { "hasnt" }),
                _ => format!("V{v} == {x}"),
            })
            .collect::<Vec<_>>()
            .join(" && ")
    }
    fn assign(&self, v: usize, x: u8) -> String {
        match (self.objects, v) {
            (true, 0) => format!("location = R{x};"),
            (true, 1) => format!("move Token to R{x};"),
            (true, _) => format!("give S{v} {}marked;", if x == 1 { "" } else { "~" }),
            _ => format!("V{v} = {x};"),
        }
    }
    fn source(&self, game: &Game) -> Result<String> {
        let mut s = String::from(
            "Serial \"260101\"; Global location; Global score; Global turns;\nObject R0 \"Room0\";\n",
        );
        if self.objects {
            s.push_str("Attribute marked; Object R1 \"Room1\"; Object R2 \"Held\"; Object Token \"Key\";\n");
            for v in 2..game.initial.len() {
                writeln!(s, "Object S{v} \"Bit{v}\";")?;
            }
        } else {
            for v in 0..game.initial.len() {
                writeln!(s, "Global V{v};")?;
            }
        }
        s.push_str("Array line -> 80; Array tokens -> 34;\n[ Main cmd;\nlocation = R0; line->0 = 79; tokens->0 = 8;\n");
        for (v, &x) in game.initial.iter().enumerate() {
            writeln!(s, "{}", self.assign(v, x))?;
        }
        s.push_str("while (true) { print \"> \"; @sread line tokens; if (tokens->1 ~= 1) continue; cmd = tokens-->1;\n");
        for &id in &self.order {
            let a = &game.actions[id];
            writeln!(
                s,
                "if (cmd == '{}' && {}) {{",
                self.words[id],
                self.condition(&a.guard)
            )?;
            for &(v, x) in &a.set {
                writeln!(s, "{}", self.assign(v, x))?;
            }
            s.push_str("}\n");
        }
        writeln!(
            s,
            "if ({}) {{ print \"VICTORY^\"; quit; }}\n}}\n];",
            self.condition(&game.goal)
        )?;
        Ok(s)
    }
    pub fn compile(&self, dir: &Path, name: &str, game: &Game) -> Result<Vec<u8>> {
        let src = dir.join(format!("{name}.inf"));
        let bin = dir.join(format!("{name}.z3"));
        fs::write(&src, self.source(game)?)?;
        let out = Command::new("inform6")
            .arg("-v3")
            .arg(src)
            .arg(&bin)
            .output()?;
        ensure!(
            out.status.success(),
            "inform6: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        fs::read(bin).map_err(Into::into)
    }
    pub fn decoder(
        &self,
        story: &[u8],
        vm: &Vm,
        size: usize,
    ) -> Result<impl Fn(&[u8]) -> Vec<u8> + use<>> {
        let globals = u16::from_be_bytes([story[12], story[13]]) as usize;

        let mut slots = Vec::new();
        if self.objects {
            let count = World::read(story)?.objects.len() / 9;
            let find = |name: &str| {
                (1..=count as u8)
                    .find(|&i| vm.get_object_name(i.into()) == name)
                    .context("missing object")
            };
            slots.push((globals + 1, find("Room0")?));
            slots.push((entry(story, find("Key")?) + 4, find("Room0")?));
            for v in 2..size {
                slots.push((entry(story, find(&format!("Bit{v}"))?), 0));
            }
        }
        Ok(move |mem: &[u8]| {
            if slots.is_empty() {
                return (0..size).map(|v| mem[globals + 7 + 2 * v]).collect();
            }
            slots
                .iter()
                .enumerate()
                .map(|(v, &(addr, base))| {
                    if v < 2 {
                        mem[addr].wrapping_sub(base)
                    } else {
                        mem[addr] >> 7
                    }
                })
                .collect()
        })
    }
}

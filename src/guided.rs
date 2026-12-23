//! Walkthrough policies run on seeded V3 prompts and emit replayable witnesses.
use crate::{Goal, Outcome, State, Vm, frotz, machine, observe_output, parent};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};

mod zork1;
mod zork2;
mod zork3;

struct Game {
    vm: Vm,
    commands: Vec<String>,
    text: String,
    trace: bool,
    ended: bool,
    target: usize,
    hit: bool,
    probes: usize,
}

impl Game {
    fn advance(&mut self) -> Result<()> {
        let (result, text) = observe_output(&mut self.vm, &Goal::Pc(usize::MAX), false, |pc| {
            self.hit |= pc == self.target
        })?;
        self.text = text;
        self.ended = !matches!(result, Outcome::Next(_));
        Ok(())
    }

    fn step(&mut self, cmd: &str) -> Result<&str> {
        ensure!(
            !self.ended,
            "command after game ended at turn {}",
            self.commands.len()
        );
        if self.trace {
            eprintln!("{} {} {}", self.commands.len() + 1, self.room(), cmd);
        }
        self.vm.handle_input(cmd.to_owned());
        self.commands.push(cmd.to_owned());
        self.probes += 1;
        self.advance()?;
        Ok(&self.text)
    }

    fn walk(&mut self, commands: &[&str]) -> Result<()> {
        for cmd in commands {
            self.step(cmd)?;
        }
        Ok(())
    }

    fn global(&self, slot: usize) -> u16 {
        let at = self.vm.globals_base() + slot * 2;
        let m = self.vm.debug_memory();
        u16::from_be_bytes([m[at], m[at + 1]])
    }
    fn parent(&self, id: u8) -> u8 {
        parent(self.vm.debug_memory(), id)
    }
    fn room(&self) -> u16 {
        self.global(0)
    }
    fn win(&self) -> bool {
        self.hit
    }
    fn checkpoint(&self) -> (State, usize) {
        (std::sync::Arc::new(self.vm.prompt()), self.commands.len())
    }
    fn restore(&mut self, save: &(State, usize)) {
        self.vm.resume_prompt(&save.0);
        self.commands.truncate(save.1);
        self.text.clear();
        self.ended = false;
        self.hit = false;
    }
}

fn suspended(g: &mut Game, guide: &str) -> Result<()> {
    let mut code = None;
    let mut steps = guide.split('#').skip(1);
    for i in 1..=66 {
        let section = steps.next().context("missing robot order")?;
        let order = section
            .strip_prefix(&format!("{i}"))
            .and_then(|s| s.strip_prefix(char::is_whitespace))
            .context("out of order robot instruction")?;
        let cmd = order
            .split_whitespace()
            .take_while(|w| {
                w.bytes().all(|b| {
                    b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b',' | b'-')
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        ensure!(!cmd.is_empty(), "empty order {i}");
        if i == 66 {
            for setup in [
                "iris,examine front panel",
                "iris,examine first circle",
                "sensa,look",
            ] {
                g.step(setup)?;
            }
        }
        let output = g.step(&cmd)?;
        if cmd == "poet,aim tv1 at sign" {
            code = Some(crate::oracle::fixtures::capture(output, "6 It says {}.")?);
        }
    }
    let code = code.context("missing camera observation")?;
    for label in [&code[..3], &code[3..]] {
        g.step(&format!("iris,press {label} circle"))?;
    }
    ensure!(
        g.text.contains("your ranking was 1.")
            && g.text.contains("You successfully completed your task"),
        "missing rank-one completion"
    );
    Ok(())
}

fn route(guide: &str, name: &str) -> Result<String> {
    let (_, body) = guide
        .split_once(&format!("{name} = {{"))
        .context("missing game")?;
    let json = body
        .lines()
        .take_while(|s| !s.starts_with('}'))
        .find_map(|s| s.trim().strip_prefix("\"walkthrough\": "))
        .context("missing walkthrough")?;
    Ok(serde_json::from_str::<String>(json.trim_end_matches(','))?.to_ascii_lowercase())
}

pub fn run(story: &[u8], name: &str, args: &[String]) -> Result<()> {
    let [path, rest @ ..] = args else {
        bail!("expected walkthrough [seed]")
    };
    ensure!(rest.len() <= 1, "expected walkthrough [seed]");
    let seed = rest
        .first()
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(1);
    let (digest, target, max) = match name {
        "suspended" => (
            "e499cef6be2af274937591bf05ba275f4b383fb35ee8f0e1e9f47b940275d655",
            0xbc0c,
            0,
        ),
        "zork1" => (
            "37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79",
            43093,
            350,
        ),
        "zork2" => (
            "3ae7d5558943e9721f3e4b273c8a7faec1a03a604e1ae4ee1cde472c21cb24ac",
            0xb539,
            400,
        ),
        "zork3" => (
            "b637a242865d059890184164ce8dec28554cc80901dcbf26c740b2d1ed0d4eb8",
            0xcf17,
            7,
        ),
        _ => bail!("unknown game"),
    };
    ensure!(
        seed > 0 && format!("{:x}", Sha256::digest(story)) == digest,
        "expected pinned {name} and positive seed"
    );
    let guide = fs::read_to_string(path)?;
    let hash = if name == "suspended" {
        "e85ece91b430bba07c0a8af8689983f0c9e6d96a73beec9a303854e711947ccb"
    } else {
        "101418bedf6f493c21b7da6cc74d9e9b4889699b84dedd1211e23e3416a35acf"
    };
    ensure!(
        format!("{:x}", Sha256::digest(&guide)) == hash,
        "unexpected walkthrough"
    );
    let start = Instant::now();
    let mut vm = machine(story, seed);
    frotz::configure(&mut vm, seed);
    let mut g = Game {
        vm,
        commands: vec![],
        text: String::new(),
        trace: std::env::var_os("INVISISOLVER_TRACE").is_some(),
        ended: false,
        target,
        hit: false,
        probes: 0,
    };
    g.advance()?;
    if name == "suspended" {
        suspended(&mut g, &guide)?;
    } else {
        let path = route(&guide, name)?;
        let commands: Vec<_> = path.split('/').collect();
        match name {
            "zork1" => zork1::solve(&mut g, &commands)?,
            "zork2" => zork2::solve(&mut g, &commands)?,
            "zork3" => zork3::solve(&mut g, &commands)?,
            _ => bail!("missing policy"),
        }
    }
    let score = (max > 0).then(|| g.global(1));
    ensure!(
        g.win() && score.is_none_or(|s| s == max),
        "{name} missed ending, room {}, score {:?}, pc hit {}",
        g.room(),
        score,
        g.hit
    );
    eprintln!(
        "{name} seed {}, {} commands, {} probes, {:.1}/s",
        seed,
        g.commands.len(),
        g.probes,
        g.probes as f64 / start.elapsed().as_secs_f64()
    );
    println!(
        "{}",
        json!({
            "game":name,"seed":seed,"solved":true,"score":score,
            "rank":(max==0).then_some(1),"commands":g.commands,"probes":g.probes,
            "story_sha256":digest,"guide_sha256":hash,"ending_pc":target
        })
    );
    Ok(())
}

//! Release-specific execution of the eight sections in Paul D. Smith's walkthrough.
use crate::{Goal, Outcome, Vm, advance_output, entry, frotz, machine, parent};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};

const STORY: &str = "94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e";
const GUIDE: &str = "d5ba45dda8f167875abfdc86955efdbcf1d14df46088582962d1d8b66b01a23d";
const COLORS: [&str; 7] = ["red", "blue", "green", "yellow", "gray", "brown", "black"];

const ROOM: usize = 0;
const SCORE: usize = 1;
const COURSE_FIXED: usize = 55;
const DEFENSE_FIXED: usize = 59;
const CHEMICAL: usize = 91;
const COMPUTER_NOTICED: usize = 92;
const LASER_HEAT: usize = 102;
const COMM_FIXED: usize = 117;
const SPECK_GONE: usize = 153;
const DELIVERIES_LEFT: usize = 187;
const POD_STAGE: usize = 216;

fn sections(text: &str) -> Result<[Vec<String>; 8]> {
    let mut blocks = Vec::new();
    let mut actions = Vec::new();
    for line in text
        .lines()
        .skip_while(|l| !l.starts_with("    w. get"))
        .chain([""])
    {
        if let Some(line) = line
            .strip_prefix("    ")
            .filter(|l| l.starts_with(|c: char| c.is_ascii_lowercase()))
        {
            actions.extend(
                line.split('.')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
            );
        } else if !actions.is_empty() {
            blocks.push(std::mem::take(&mut actions));
        }
    }
    blocks
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected eight walkthrough sections"))
}

struct Run {
    vm: Vm,
    commands: Vec<String>,
    milestones: Vec<(&'static str, usize)>,
    started: Instant,
    colors: Vec<&'static str>,
    ending: bool,
}

impl Run {
    fn global(&self, slot: usize) -> u16 {
        let m = self.vm.debug_memory();
        let i = self.vm.globals_base() + 2 * slot;
        u16::from_be_bytes([m[i], m[i + 1]])
    }

    fn open(&self, obj: u8) -> bool {
        let m = self.vm.debug_memory();
        m[entry(m, obj) + 1] & 16 != 0
    }

    fn repairs(&self) -> [bool; 3] {
        [COMM_FIXED, COURSE_FIXED, DEFENSE_FIXED].map(|slot| self.global(slot) != 0)
    }

    fn mark(&mut self, name: &'static str) {
        let n = self.commands.len();
        self.milestones.push((name, n));
        eprintln!(
            "Planetfall {name}, {n} commands, {:.1}/s",
            n as f64 / self.started.elapsed().as_secs_f64()
        );
    }

    fn step(&mut self, cmd: &str) -> Result<()> {
        ensure!(!self.ending, "command after ending");
        self.vm.handle_input(cmd.into());
        self.commands.push(cmd.into());
        let (out, text) = advance_output(&mut self.vm, &Goal::Pc(usize::MAX), false)?;
        self.ending = text.contains("promotion to Lieutenant First Class")
            && text.contains("80 (out of 80 points)");
        if !matches!(out, Outcome::Next(_)) || text.contains("Would you like to restart") {
            ensure!(
                self.ending,
                "game ended on turn {} ({cmd})",
                self.commands.len()
            );
        }
        Ok(())
    }

    fn block(&mut self, actions: &[String]) -> Result<()> {
        for cmd in actions {
            self.step(cmd)?;
        }
        Ok(())
    }

    fn until(&mut self, cmd: &str, done: impl Fn(&Self) -> bool) -> Result<()> {
        while !done(self) {
            ensure!(
                self.commands.len() < 1000,
                "unreached event during {cmd}, room {}",
                self.global(ROOM)
            );
            self.step(cmd)?;
        }
        Ok(())
    }

    fn coolant(&mut self, route: &[String]) -> Result<()> {
        let before = self.global(DELIVERIES_LEFT);
        let color = *COLORS
            .get(usize::from(self.global(CHEMICAL).wrapping_sub(1)))
            .context("unknown enunciator light")?;
        self.colors.push(color);
        for cmd in route {
            self.step(&cmd.replace("[COLOR]", color))?;
        }
        ensure!(
            self.global(DELIVERIES_LEFT).checked_add(1) == Some(before),
            "coolant delivery failed ({color}), room {}",
            self.global(ROOM)
        );
        Ok(())
    }

    fn solve(&mut self, guide: [Vec<String>; 8]) -> Result<()> {
        let [
            ship,
            delivery,
            rest,
            shuttle,
            board,
            computer,
            microbe,
            escape,
        ] = guide;
        self.until("wait", |r| r.open(182))?;
        self.block(&ship[..2])?;
        ensure!(
            parent(self.vm.debug_memory(), 52) == 230,
            "outside safety webbing"
        );
        self.mark("webbing");
        self.until("wait", |r| r.global(POD_STAGE) == 15)?;
        self.mark("landed");
        self.step("wait")?;
        let exit = ship
            .iter()
            .position(|c| c == "get out of webbing")
            .context("missing pod exit")?;
        self.block(&ship[exit..])?;
        ensure!(
            self.global(ROOM) == 73,
            "failed to reach communications, room {}",
            self.global(ROOM)
        );
        self.communications(&delivery, &rest)?;
        self.repairs_and_floyd(&shuttle, &board)?;
        self.endgame(&computer, &microbe, &escape)
    }

    fn communications(&mut self, delivery: &[String], rest: &[String]) -> Result<()> {
        for _ in 0..self.global(DELIVERIES_LEFT).min(2) {
            self.coolant(delivery)?;
        }
        self.block(rest)?;
        ensure!(self.global(ROOM) == 70, "failed to return from kitchen");
        if self.global(COMM_FIXED) == 0 {
            let west = delivery
                .iter()
                .position(|c| c == "w")
                .context("missing tower junction")?;
            self.coolant(&delivery[west + 1..])?;
            self.block(&delivery[..west])?;
        } else {
            self.step("e")?;
        }
        ensure!(
            self.global(COMM_FIXED) != 0 && self.global(ROOM) == 35,
            "communications not restored"
        );
        self.mark("communications");
        Ok(())
    }

    fn repairs_and_floyd(&mut self, shuttle: &[String], board: &[String]) -> Result<()> {
        self.block(shuttle)?;
        ensure!(
            self.global(COURSE_FIXED) != 0 && self.global(ROOM) == 115,
            "course control failed, room {}",
            self.global(ROOM)
        );
        self.mark("course control");
        for cmd in board {
            if cmd.starts_with("floyd,") {
                self.until("wait", |r| {
                    u16::from(parent(r.vm.debug_memory(), 31)) == r.global(ROOM)
                })?;
            }
            self.step(cmd)?;
            if cmd.starts_with("floyd, get") {
                ensure!(
                    parent(self.vm.debug_memory(), 46) == 52,
                    "Floyd did not deliver the board on turn {}",
                    self.commands.len()
                );
            }
        }
        ensure!(
            self.global(DEFENSE_FIXED) != 0 && self.global(ROOM) == 105,
            "defense failed, room {}",
            self.global(ROOM)
        );
        self.mark("defense");
        self.until("wait", |r| r.global(COMPUTER_NOTICED) != 0)
    }

    fn endgame(
        &mut self,
        computer: &[String],
        microbe: &[String],
        escape: &[String],
    ) -> Result<()> {
        let (shot, approach) = computer
            .split_last()
            .context("missing computer instructions")?;
        self.block(approach)?;
        ensure!(
            self.global(ROOM) == 137,
            "computer entry failed, room {}",
            self.global(ROOM)
        );
        self.until(shot, |r| r.global(SPECK_GONE) != 0)?;
        self.mark("speck removed");
        let (fire, dial) = microbe.split_last().context("missing laser instructions")?;
        self.block(dial)?;
        self.until(fire, |r| r.global(LASER_HEAT) >= 9)?;
        let (north, finish) = escape.split_last().context("missing ending")?;
        let button = finish
            .iter()
            .rposition(|c| c == "press button")
            .context("missing final lift")?;
        self.block(&finish[..=button])?;
        ensure!(
            self.repairs() == [true; 3] && self.global(ROOM) == 113,
            "final lift unreachable, room {}",
            self.global(ROOM)
        );
        self.until("wait", |r| r.open(119))?;
        self.step(north)?;
        ensure!(
            self.ending && self.global(SCORE) == 80,
            "promotion or perfect score missing"
        );
        self.mark("promotion");
        Ok(())
    }
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let [path, rest @ ..] = args else {
        bail!("expected walkthrough [seed]")
    };
    ensure!(rest.len() <= 1, "expected walkthrough [seed]");
    let seed = rest
        .first()
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(1);
    ensure!(
        seed > 0 && format!("{:x}", Sha256::digest(story)) == STORY,
        "expected Planetfall release 37 and a positive seed"
    );
    let text = fs::read_to_string(path)?;
    ensure!(
        format!("{:x}", Sha256::digest(&text)) == GUIDE,
        "unexpected planetfall.step1 fixture"
    );
    let mut vm = machine(story, seed);
    frotz::configure(&mut vm, seed);
    let (Outcome::Next(_), _) = advance_output(&mut vm, &Goal::Pc(usize::MAX), false)? else {
        bail!("missing first prompt")
    };
    let mut game = Run {
        vm,
        commands: vec![],
        milestones: vec![],
        started: Instant::now(),
        colors: vec![],
        ending: false,
    };
    game.solve(sections(&text)?)?;
    println!(
        "{}",
        json!({
            "solved":game.ending, "seed":seed, "score":game.global(SCORE),
            "repairs":game.repairs(), "milestones":game.milestones,
            "colors":game.colors, "commands":game.commands,
            "story_sha256":STORY, "guide_sha256":GUIDE
        })
    );
    Ok(())
}

//! Walkthrough policies run on seeded V3 prompts and emit replayable witnesses.
use crate::{Goal, Outcome, State, Vm, frotz, machine, observe_output, parent};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};

mod plan;

struct Game {
    vm: Vm,
    commands: Vec<String>,
    guide_steps: Vec<(usize, usize, u16, u16)>,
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
    fn checkpoint(&self) -> (State, usize, String, bool, bool) {
        (
            std::sync::Arc::new(self.vm.prompt()),
            self.commands.len(),
            self.text.clone(),
            self.ended,
            self.hit,
        )
    }
    fn restore(&mut self, save: (State, usize, String, bool, bool)) {
        self.vm.resume_prompt(&save.0);
        self.commands.truncate(save.1);
        self.guide_steps
            .truncate(self.guide_steps.partition_point(|step| step.0 < save.1));
        self.text = save.2;
        self.ended = save.3;
        self.hit = save.4;
    }
}

fn robot_orders(guide: &str) -> Result<Vec<String>> {
    let mut orders = Vec::new();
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
        orders.push(cmd);
    }
    Ok(orders)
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

pub fn run(story: &[u8], name: &str, args: &[String]) -> Result<()> {
    let [path, rest @ ..] = args else {
        bail!("expected walkthrough [seed]")
    };
    let mut remaining = rest.iter().map(String::as_str).peekable();
    let seed = remaining
        .next_if(|x| !x.starts_with("--"))
        .map(str::parse::<u32>)
        .transpose()?
        .unwrap_or(1);
    let mut inspect = false;
    let mut custom = None;
    for option in remaining {
        if option == "--show-plan" {
            inspect = true;
        } else if let Some(file) = option.strip_prefix("--plan=") {
            ensure!(custom.is_none(), "duplicate plan");
            custom = Some(fs::read_to_string(file)?);
        } else {
            bail!("unexpected argument {option}")
        }
    }
    let (digest, target, max, source) = match name {
        "planetfall" => (
            "94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e",
            78302,
            80,
            include_str!("guided/planetfall.json"),
        ),
        "suspended" => (
            "e499cef6be2af274937591bf05ba275f4b383fb35ee8f0e1e9f47b940275d655",
            0xbc0c,
            0,
            include_str!("guided/suspended.json"),
        ),
        "zork1" => (
            "37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79",
            43093,
            350,
            include_str!("guided/zork1.json"),
        ),
        "zork2" => (
            "3ae7d5558943e9721f3e4b273c8a7faec1a03a604e1ae4ee1cde472c21cb24ac",
            0xb539,
            400,
            include_str!("guided/zork2.json"),
        ),
        "zork3" => (
            "b637a242865d059890184164ce8dec28554cc80901dcbf26c740b2d1ed0d4eb8",
            0xcf17,
            7,
            include_str!("guided/zork3.json"),
        ),
        _ => bail!("unknown game"),
    };
    ensure!(
        seed > 0 && format!("{:x}", Sha256::digest(story)) == digest,
        "expected pinned {name} and positive seed"
    );
    let guide = fs::read_to_string(path)?;
    let hash = if name == "planetfall" {
        "d5ba45dda8f167875abfdc86955efdbcf1d14df46088582962d1d8b66b01a23d"
    } else if name == "suspended" {
        "e85ece91b430bba07c0a8af8689983f0c9e6d96a73beec9a303854e711947ccb"
    } else {
        "101418bedf6f493c21b7da6cc74d9e9b4889699b84dedd1211e23e3416a35acf"
    };
    ensure!(
        format!("{:x}", Sha256::digest(&guide)) == hash,
        "unexpected walkthrough"
    );
    let commands = match name {
        "planetfall" => sections(&guide)?
            .into_iter()
            .flatten()
            .map(|s| s.replace("[COLOR]", "${COLOR}"))
            .collect(),
        "suspended" => robot_orders(&guide)?,
        _ => route(&guide, name)?.split('/').map(String::from).collect(),
    };
    let source = custom.as_deref().unwrap_or(source);
    let program: plan::Program = serde_json::from_str(source)?;
    let stats = plan::Stats::check(&program, commands.len())?;
    if inspect {
        println!("{source}");
        return Ok(());
    }
    let start = Instant::now();
    let mut vm = machine(story, seed);
    frotz::configure(&mut vm, seed);
    let mut g = Game {
        vm,
        commands: vec![],
        guide_steps: vec![],
        text: String::new(),
        trace: std::env::var_os("INVISISOLVER_TRACE").is_some(),
        ended: false,
        target,
        hit: false,
        probes: 0,
    };
    g.advance()?;
    let mut runner = plan::Runner {
        game: g,
        program: &program,
        guide: &commands,
        stats,
        env: Default::default(),
    };
    runner.execute(&program["main"])?;
    let plan::Runner {
        env,
        stats,
        game: g,
        ..
    } = runner;
    let score = (max > 0).then(|| g.global(1));
    ensure!(
        g.win() && score.is_none_or(|s| s == max),
        "{name} missed ending, room {}, score {:?}, pc hit {}",
        g.room(),
        score,
        g.hit
    );
    if name == "suspended" {
        ensure!(
            g.text.contains("your ranking was 1.")
                && g.text.contains("You successfully completed your task"),
            "rank one was not achieved"
        );
    }
    let mut extra = json!({});
    if name == "planetfall" {
        ensure!(
            g.text.contains("promotion to Lieutenant First Class")
                && g.text.contains("80 (out of 80 points)"),
            "missing promotion or perfect score"
        );
        extra["colors"] = json!(env.labels.get("COLOR"));
        extra["repairs"] = json!([117, 55, 59].map(|slot| g.global(slot) != 0));
        extra["milestones"] = json!(env.milestones);
    }
    eprintln!(
        "{name} seed {}, {} commands, {} probes, {:.1}/s",
        seed,
        g.commands.len(),
        g.probes,
        g.probes as f64 / start.elapsed().as_secs_f64()
    );
    let mut report = json!({
        "game":name,"seed":seed,"solved":true,"score":score,
        "rank":(max==0).then_some(1),"commands":g.commands,"probes":g.probes,
        "guide_steps":g.guide_steps,
        "story_sha256":digest,"guide_sha256":hash,"ending_pc":target,
        "plan_stats":stats,"plan_sha256":format!("{:x}",Sha256::digest(source))
    });
    report
        .as_object_mut()
        .unwrap()
        .append(extra.as_object_mut().unwrap());
    println!("{report}");
    Ok(())
}

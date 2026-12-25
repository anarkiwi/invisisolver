//! Seeded RANDOM semantics and replays for interoperability with dfrotz 2.54.
use anyhow::{Context, Result, bail, ensure};
use encrusted_heart::{
    options::Options,
    traits::{TextStyle, UI},
    zmachine::{Step, Zmachine},
    zscii::ZChar,
};
use serde_json::json;

#[derive(Default)]
struct Screen {
    text: String,
    transcript: String,
}

impl UI for Screen {
    fn print(&mut self, text: &str, _: TextStyle) {
        self.text.push_str(text);
    }
    fn print_upper(&mut self, _: &str, _: TextStyle, _: u16, _: u16) {}
    fn print_transcript(&mut self, text: &str) {
        self.transcript.push_str(text);
    }
    fn print_object(&mut self, text: &str) {
        self.text.push_str(text);
    }
    fn debug(&mut self, _: &str) {}
    fn set_status_bar(&mut self, _: &str, _: &str) {}
}

pub fn configure<U: UI>(vm: &mut Zmachine<U>, seed: u32) {
    vm.options.rand_seed = [seed, seed, 0, 0];
    vm.random_override = Some(draw);
}

fn draw([initial, state, period, index]: &mut [u32; 4], range: i16) -> u16 {
    if range <= 0 {
        let seed = u32::from(range.unsigned_abs());
        *period = if seed < 1000 { seed } else { 0 };
        *index = 0;
        *state = if seed == 0 { *initial } else { seed };
        return 0;
    }
    let sample = if *period > 0 {
        let n = *index;
        *index = (n + 1) % *period;
        n
    } else {
        *state = state.wrapping_mul(22_695_477).wrapping_add(1);
        (*state >> 16) & 0x7fff
    };
    1 + (sample as u16) % (range as u16)
}

/// Read an input line as dfrotz does. A backslash escapes a key that is not text.
fn keys(line: &str, table: &[char]) -> Result<Vec<ZChar>> {
    let mut chars = line.chars();
    let mut keys = Vec::new();
    while let Some(c) = chars.next() {
        keys.push(match c {
            '\\' => match chars.next().context("unfinished escape")? {
                '^' => ZChar::UP,
                '.' => ZChar::DOWN,
                '<' => ZChar::LEFT,
                '>' => ZChar::RIGHT,
                '[' => ZChar::ESC,
                '?' => ZChar::DELETE,
                '0' => ZChar(142),
                n @ '1'..='9' => ZChar(132 + n as u8 - b'0'),
                other => bail!("unknown escape {other:?}"),
            },
            c => ZChar::from_char(c, table).with_context(|| format!("no key for {c:?}"))?,
        });
    }
    Ok(keys)
}

/// Answer one prompt with an input line. `\\t` lets the timer of a timed prompt run out.
fn answer<U: UI>(vm: &mut Zmachine<U>, prompt: &Step, line: &str) -> Result<()> {
    if line == "\\t" {
        ensure!(vm.run_timer(), "the prompt has no timer");
        return Ok(());
    }
    let mut keys = keys(line, vm.unicode_table())?;
    if *prompt == Step::ReadChar {
        ensure!(keys.len() < 2, "expected one key instead of {line:?}");
        vm.handle_read_char(keys.pop().unwrap_or(ZChar::RETURN));
        return Ok(());
    }
    let end = keys
        .pop_if(|key| vm.terminates(*key))
        .unwrap_or(ZChar::RETURN);
    let table = vm.unicode_table();
    let text = keys.iter().map(|key| key.to_char(table)).collect();
    ensure!(vm.handle_input_key(text, end), "the line is pending");
    Ok(())
}

/// Play input lines and print what the story shows at every stop as a line of JSON. A comparison can
/// tell from it when dfrotz asks for a file name.
pub fn replay(story: &[u8], inputs: &str, seed: u32) -> Result<()> {
    ensure!(
        story.len() >= 64 && matches!(story[0], 3..=5),
        "expected trusted V3, V4 or V5 story"
    );
    let mut vm = Zmachine::new(story.to_vec(), Screen::default(), Options::default());
    configure(&mut vm, seed);
    let mut inputs = inputs.lines();
    loop {
        let mut budget = 10_000_000;
        let step = vm.run_until(|_| {
            budget -= 1;
            budget == 0
        });
        let Screen { text, transcript } = std::mem::take(&mut vm.ui);
        let recording = vm.debug_memory()[0x11] & 1 != 0;
        let stop = step
            .as_ref()
            .map_or(None, Option::as_ref)
            .map(|step| match step {
                Step::Save(_) => "Save".into(),
                step => format!("{step:?}"),
            });
        println!(
            "{}",
            json!({"stop":stop,"text":text,"upper":vm.upper_window(),"cursor":vm.upper_cursor(),"transcript":transcript,"recording":recording,
                "timer":vm.timer(),"error":step.as_ref().err().map(ToString::to_string)})
        );
        match step?.context("instruction budget exceeded")? {
            Step::Done => return Ok(()),
            Step::Save(_) => vm.handle_save_result(false),
            Step::Restore => vm.handle_restore_result(),
            Step::Timer(_) => {}
            prompt => match inputs.next() {
                Some(line) => answer(&mut vm, &prompt, line)?,
                None => return Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    #[test]
    fn story_seed_and_restart() {
        let mut stream = [1, 1, 0, 0];
        let first = draw(&mut stream, 100);
        assert_eq!(first, 47);
        assert_eq!(draw(&mut stream, -3), 0);
        assert_eq!([1, 2, 3, 1], std::array::from_fn(|_| draw(&mut stream, 10)));
        assert_eq!(draw(&mut stream, 0), 0);
        assert_eq!(draw(&mut stream, 100), first);
        draw(&mut stream, -1000);
        assert_eq!(stream, [1, 1000, 0, 0]);
    }

    fn replay(story: &str, path: Vec<String>, check: &str) -> String {
        replay_seed(story, path, check, 1)
    }

    fn replay_seed(story: &str, path: Vec<String>, check: &str, seed: u32) -> String {
        let mut child = Command::new("/usr/games/dfrotz")
            .args(["-m", "-p", "-w", "200", "-s", &seed.to_string(), story])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}\n{check}\nquit\ny",
            path.join("\n")
        )
        .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn victory_prefix() -> anyhow::Result<()> {
        let file = "target/zork1.z3";
        let budget = if cfg!(feature = "prompt-words") {
            5000
        } else {
            1024
        };
        let result =
            crate::victory::report(&std::fs::read(file)?, "Inside the Barrow", Some(budget))?;
        let search = &result["search"];
        let score = search["score"].as_u64().unwrap();
        assert!(score >= 35);
        let path = search["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|cmd| cmd.as_str().unwrap().to_owned())
            .collect();
        let output = replay(file, path, "score\nlook in case");
        if cfg!(feature = "prompt-words") {
            let (_, contents) = output
                .rsplit_once("Your collection of treasures consists of:")
                .unwrap();
            assert!(contents.contains("A platinum bar"));
        }
        assert!(output.contains(&format!("Your score is {score} (total of 350 points)")));
        assert!(!output.contains("You have died"));
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn carousel() -> anyhow::Result<()> {
        let file = "target/zork2.z3";
        let story = std::fs::read(file)?;
        let mut lengths = Vec::new();
        for seed in [1, 2] {
            let path = crate::solve(
                &story,
                crate::Goal::parse("state=carry(lamp);on(lamp);at(Menhir Room)")?,
                16,
                seed,
                ["--graph", "--causal", "--explore", "--frotz"]
                    .map(String::from)
                    .into(),
            )?;
            lengths.push(path.len());
            let output = replay_seed(file, path, "look\ninventory", seed);
            let end = output.rsplit_once("Menhir Room").unwrap().1;
            assert!(end.contains("You are carrying:\n  A lamp (providing light)"));
        }
        assert_ne!(lengths[0], lengths[1]);
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn royal_puzzle_exit() -> anyhow::Result<()> {
        let file = "target/zork3.z3";
        let commands = [
            "--graph",
            "--symbolic",
            "--from=tests/royal.txt",
            "--frotz",
            "--states=100000",
            "n",
            "ne",
            "e",
            "se",
            "s",
            "sw",
            "w",
            "nw",
            "push east wall",
            "push south wall",
            "push west wall",
            "push north wall",
            "get book",
            "put book in slot",
        ];
        let path = crate::solve(
            &std::fs::read(file)?,
            crate::Goal::parse("room=Side Room")?,
            11,
            1,
            commands.map(String::from).into(),
        )?;
        let prefix = std::fs::read_to_string("tests/royal.txt")?;
        let transcript = prefix.lines().map(String::from).chain(path).collect();
        let output = replay(file, transcript, "look");
        let (_, after) = output
            .split_once("Royal Puzzle Exit Fee Paid")
            .expect("exit fee");
        assert!(after.contains("Side Room"));
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn timed_pod() -> anyhow::Result<()> {
        let file = "target/planetfall.z3";
        let path = crate::solve(
            &std::fs::read(file)?,
            crate::Goal::parse("room=Escape Pod")?,
            12,
            1,
            ["--graph", "--causal", "--explore", "--frotz"]
                .map(String::from)
                .into(),
        )?;
        assert!(path.iter().any(|c| c == "z" || c == "wait"));
        let output = replay(file, path, "look");
        let (_, after) = output
            .split_once("door to port slides open")
            .expect("timed door");
        assert!(after.contains("Escape Pod"));
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn cross_interpreter_deposits() {
        let file = "target/zork1.z3";
        let route = crate::solve(
            &std::fs::read(file).unwrap(),
            crate::Goal::Deposit(3),
            55,
            1,
            ["--explore", "--iw1", "--frotz"].map(String::from).into(),
        )
        .unwrap();
        let output = replay(file, route, "score\nlook in case");
        let case = output
            .rsplit_once("Your collection of treasures consists of:")
            .unwrap()
            .1;
        for item in ["painting", "jewel-encrusted egg", "leather bag of coins"] {
            assert!(case.contains(item), "{case}");
        }
        assert!(case.contains("70 (total of 350 points)"));
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn cross_interpreter_delivery() {
        let file = "target/suspended.z3";
        let route = crate::solve(
            &std::fs::read(file).unwrap(),
            crate::Goal::parse("in=tres:Central Chamber;quart:Central Chamber").unwrap(),
            8,
            1,
            ["--actors", "--iw1", "--frotz"].map(String::from).into(),
        )
        .unwrap();
        let output = replay(file, route, "poet,look");
        let room = output
            .rsplit_once("Internal map reference -- Central Chamber")
            .unwrap()
            .1;
        assert!(
            room.contains("brain tres") && room.contains("brain quart"),
            "{room}"
        );
    }
}

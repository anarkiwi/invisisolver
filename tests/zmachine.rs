use anyhow::{Context, Result, ensure};
use encrusted_heart::{
    options::Options,
    zmachine::{Step, Zmachine},
    zscii::ZChar,
};
use invisisolver::Output;
use std::fs;

type Vm = Zmachine<Output>;

fn load(path: &str) -> Result<Vm> {
    let story = fs::read(path).with_context(|| path.to_owned())?;
    let options = Options {
        rand_seed: [1; 4],
        ..Options::default()
    };
    Ok(Vm::new(story, Output::default(), options))
}

fn stop(vm: &mut Vm) -> Result<(Step, String)> {
    let mut budget = 1_000_000;
    let step = vm.run_until(|_| {
        budget -= 1;
        budget == 0
    });
    let text = std::mem::take(&mut vm.ui.0);
    Ok((step?.context("no prompt")?, text))
}

fn send(vm: &mut Vm, line: &str) -> Result<String> {
    vm.handle_input(line.into());
    let (step, text) = stop(vm)?;
    ensure!(step == Step::ReadLine, "stopped at {step:?}");
    Ok(text)
}

fn windows(version: u8) -> Result<Vm> {
    let mut vm = load(&format!("target/windows.z{version}"))?;
    assert_eq!(stop(&mut vm)?, (Step::ReadLine, "> ".into()));
    Ok(vm)
}

/// The inputs and the output of an upstream regression test. A line that starts with `>` has input.
fn regtest(name: &str) -> Result<()> {
    let path = format!(".deps/encrusted-heart/tests/{name}");
    let mut vm = load(&path)?;
    let (mut step, mut text) = stop(&mut vm)?;
    let expected = fs::read_to_string(path + ".regtest")?;
    let mut header = false;
    let mut found = text.lines();
    for line in expected.lines().map(str::trim) {
        if let Some(input) = line.strip_prefix("> ") {
            assert_eq!(step, Step::ReadLine);
            vm.handle_input(input.into());
            (step, text) = stop(&mut vm)?;
            found = text.lines();
        }
        // The header report describes the interpreter's features, not a result.
        header = line.starts_with("Header (No tests)") || header && !line.starts_with("Print");
        if !header && !line.is_empty() && !line.starts_with(['*', '>', '#']) {
            assert!(
                found.any(|found| found.trim() == line),
                "{name}: {line:?} is missing"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn upstream_conformance() -> Result<()> {
    ["czech.z3", "czech.z4", "czech.z5", "praxix.z5"]
        .into_iter()
        .try_for_each(regtest)
}

#[test]
#[ignore = "requires fixtures"]
fn line_input() -> Result<()> {
    let mut vm = windows(4)?;
    assert_eq!(
        send(&mut vm, "Wait, KEY\u{416}")?,
        "wait, key?|4@1|1@5|4@7\n> "
    );
    assert_eq!(send(&mut vm, "abcdefghijklmno")?, "abcdefghijk|11@1\n> ");
    assert!(!vm.handle_input_key("look".into(), ZChar(133)));
    assert_eq!(send(&mut vm, "")?, "\n> ");

    let mut vm = windows(5)?;
    assert_eq!(send(&mut vm, "Wait, KEY")?, "13: wait, key|4@3|1@7|3@9\n> ");
    assert_eq!(
        send(&mut vm, "abcdefghijklmno")?,
        "13: abcdefghijk|11@3\n> "
    );
    assert!(!vm.handle_input_key("look".into(), ZChar(134)));
    assert!(!vm.handle_input_key("look".into(), ZChar::ESC));
    assert!(vm.handle_input_key("look".into(), ZChar(133)));
    assert_eq!(stop(&mut vm)?, (Step::ReadLine, "133: look|4@3\n> ".into()));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn timed_input() -> Result<()> {
    for (version, aborted) in [(4, "\n> "), (5, "0:\n> ")] {
        let mut vm = windows(version)?;
        assert_eq!(vm.timer().context("no timer")?.0, 10);
        let prompt = vm.prompt();
        for ended in [false, false, true] {
            assert!(vm.run_timer());
            assert_eq!(stop(&mut vm)?, (Step::Timer(ended), String::new()));
        }
        assert!(vm.timer().is_none() && !vm.run_timer());
        assert_eq!(stop(&mut vm)?, (Step::ReadLine, aborted.into()));
        assert_eq!(vm.upper_window(), " Ticks 3");

        vm.resume_prompt(&prompt);
        assert!(vm.run_timer());
        assert_eq!(stop(&mut vm)?.0, Step::Timer(false));
        assert!(vm.prompt() != prompt);
        assert!(send(&mut vm, "wait")?.contains("wait|4@"));
        assert_eq!(vm.upper_window(), " Ticks 1");

        vm.handle_input("key".into());
        assert_eq!(stop(&mut vm)?.0, Step::ReadChar);
        for ended in [false, true] {
            assert!(vm.run_timer());
            assert_eq!(stop(&mut vm)?.0, Step::Timer(ended));
        }
        assert_eq!(stop(&mut vm)?, (Step::ReadLine, "0\n> ".into()));
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn prompts_resume() -> Result<()> {
    for version in [4, 5] {
        let mut vm = windows(version)?;
        send(&mut vm, if version == 5 { "snapshot" } else { "wait" })?;
        let line = vm.prompt();
        let first = send(&mut vm, "random")?;
        assert_ne!(send(&mut vm, "random")?, first);
        vm.handle_input("key".into());
        assert_eq!(stop(&mut vm)?.0, Step::ReadChar);
        let key = vm.prompt();
        for zscii in [129, 133, b'x', 13] {
            vm.resume_prompt(&key);
            assert!(vm.prompt() == key);
            vm.handle_read_char(ZChar(zscii));
            assert_eq!(stop(&mut vm)?, (Step::ReadLine, format!("{zscii}\n> ")));
        }
        vm.resume_prompt(&line);
        assert!(vm.prompt() == line);
        assert_eq!(send(&mut vm, "random")?, first);
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn undo() -> Result<()> {
    let mut vm = windows(5)?;
    assert!(send(&mut vm, "undo")?.ends_with("undone 0\n> "));
    let before = vm.prompt();
    assert!(send(&mut vm, "snapshot")?.ends_with("saved 1\n> "));
    let saved = vm.prompt();
    assert!(vm.run_timer());
    assert_eq!(stop(&mut vm)?.0, Step::Timer(false));
    assert!(send(&mut vm, "wait")?.contains("wait"));
    assert_eq!(vm.upper_window(), " Ticks 1");
    assert_eq!(send(&mut vm, "undo")?, "13: undo|4@3\nsaved 2\n> ");
    assert_eq!(vm.upper_window(), " Ticks 0");
    assert!(send(&mut vm, "undo")?.ends_with("undone 0\n> "));
    vm.resume_prompt(&before);
    assert!(send(&mut vm, "undo")?.ends_with("undone 0\n> "));
    vm.resume_prompt(&saved);
    assert!(send(&mut vm, "undo")?.ends_with("saved 2\n> "));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn upper_window() -> Result<()> {
    let mut vm = windows(5)?;
    assert!(vm.upper_cursor().is_none());
    assert_eq!(send(&mut vm, "table")?, "13: table|5@3\n> ");
    assert_eq!(vm.upper_window(), " Ticks 0\n   ab\n   cd\n   ef");
    let prompt = vm.prompt();
    send(&mut vm, "clear")?;
    assert_eq!(vm.upper_window(), " Ticks 0");
    vm.resume_prompt(&prompt);
    assert_eq!(vm.upper_window(), " Ticks 0\n   ab\n   cd\n   ef");
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn dictionary_encoding() -> Result<()> {
    // Z-characters 6 to 11 and three pads, five bits each.
    let words = [0x18E8u16, 0x254B, 0x94A5].map(|word| (word as i16).to_string());
    assert!(send(&mut windows(5)?, "encode")?.contains(&words.join(" ")));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn story_errors() -> Result<()> {
    for (command, error) in [("pop", "empty stack"), ("divide", "division by zero")] {
        let mut vm = windows(5)?;
        let prompt = vm.prompt();
        vm.handle_input(command.into());
        let message = stop(&mut vm).unwrap_err().to_string();
        assert!(message.starts_with(error), "{message}");
        vm.resume_prompt(&prompt);
        assert_eq!(send(&mut vm, "wait")?, "13: wait|4@3\n> ");
    }
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn invalid_code() -> Result<()> {
    let mut story = fs::read("target/windows.z5")?;
    let pc = usize::from(u16::from_be_bytes([story[6], story[7]]));
    // Unused opcodes, a missing routine, a jump out of the story and a bad window.
    for code in [
        &[0x00, 0, 0][..],
        &[0xBE, 0xFF, 0xFF],
        &[0xBE, 0x1D, 0xFF],
        &[0x8F, 0xFF, 0xFF],
        &[0x8C, 0x7F, 0xFF, 0xBA],
        &[0x8C, 0x80, 0x00],
        &[0xEB, 0x7F, 9],
        &[0xB1],
    ] {
        story[pc..pc + code.len()].copy_from_slice(code);
        let mut vm = Zmachine::new(story.clone(), Output::default(), Options::default());
        assert!(stop(&mut vm).is_err(), "{code:x?}");
    }
    // A routine that only calls itself.
    let routine = (pc + 3).next_multiple_of(4);
    let [high, low] = u16::try_from(routine / 4)?.to_be_bytes();
    story[pc..pc + 3].copy_from_slice(&[0x8F, high, low]);
    story[routine..routine + 4].copy_from_slice(&[0, 0x8F, high, low]);
    let mut vm = Zmachine::new(story, Output::default(), Options::default());
    let error = stop(&mut vm).unwrap_err().to_string();
    assert!(error.starts_with("calls nested too deep"), "{error}");
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn replays() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let inputs = dir.path().join("inputs");
    fs::write(&inputs, "look\\1\n\\t\nkey\n\\^\ntable\n")?;
    let run = |story: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_invisisolver"))
            .args([story, "--replay", inputs.to_str().unwrap(), "1"])
            .output()
    };
    let out = run("target/windows.z5")?;
    assert!(out.status.success());
    let stops = String::from_utf8(out.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<serde_json::Value>, _>>()?;
    let texts: Vec<_> = stops.iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert_eq!(
        texts[1..],
        [
            "133: look|4@3\n> ",
            "",
            "",
            "13: key|3@3\n",
            "129\n> ",
            "13: table|5@3\n> "
        ]
    );
    assert_eq!(stops[2]["stop"], "Timer(false)");
    assert_eq!(stops[6]["upper"], " Ticks 1\n   ab\n   cd\n   ef");
    fs::write(&inputs, "look\\q")?;
    assert!(!run("target/windows.z5")?.status.success());
    Ok(())
}

//! Seeded RANDOM semantics for interoperability with dfrotz 2.54.
pub fn configure(vm: &mut crate::Vm, seed: u32) {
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
    fn zil_dispatch_and_storage() -> anyhow::Result<()> {
        use serde_json::{Value, json};
        let dir = tempfile::tempdir_in("target")?;
        crate::generated::adventure::run(&[
            dir.path().to_str().unwrap().into(),
            "0".into(),
            "1".into(),
            "--zil".into(),
        ])?;
        let case = dir.path().join("0");
        let path = std::fs::read_to_string(case.join("win.txt"))?
            .lines()
            .map(String::from)
            .collect::<Vec<_>>();
        let mut model = None;
        let reference: Value =
            serde_json::from_slice(&std::fs::read(case.join("reference.json"))?)?;
        for name in ["signal", "attribute", "property"] {
            let file = case.join(name).with_extension("z3");
            let story = std::fs::read(&file)?;
            let inferred = crate::infer::report(&story, "You have won")?;
            let m = &inferred["model"];
            assert_eq!(model.get_or_insert_with(|| m.clone()), m);
            let timer = m["timer"].as_u64().unwrap();
            let duration = m["rules"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|r| r["set"].as_array().unwrap())
                .filter(|p| p[0] == timer)
                .filter_map(|p| p[1].as_u64())
                .max()
                .unwrap();
            assert_eq!(duration, reference["window"]);
            assert_eq!(inferred["verified_steps"], path.len());
            assert!(inferred["verified_alternatives"].as_u64().unwrap() > 0);
            let solution = inferred["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect();
            assert!(replay(file.to_str().unwrap(), solution, "quit").contains("You have won"));
            let stats: Value =
                serde_json::from_slice(&std::fs::read(case.join(name).with_extension("json"))?)?;
            let analysis = crate::analyze::report(&story, &["look".into(), "north".into()])?;
            assert_eq!(analysis["syntax_rows"], 84);
            assert_eq!(analysis["action_count"], 61);
            assert_eq!(
                analysis["observed"]["probes"][1]["dispatch"][0]["actions"],
                json!([4])
            );
            let mut route = crate::solve(
                &story,
                crate::Goal::parse("room=Workshop")?,
                1,
                1,
                vec!["--zil".into()],
            )?;
            assert_eq!(route.len(), 1);
            route.extend(path[1..].iter().cloned());
            assert!(replay(file.to_str().unwrap(), route.clone(), "quit").contains("You have won"));
            route.pop();
            route.extend(std::iter::repeat_n("wait".to_string(), 10));
            let expired = replay(file.to_str().unwrap(), route, path.last().unwrap());
            assert!(expired.contains("The ferry has passed") && !expired.contains("You have won"));
            let read = stats["turns"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["command"] == "read log")
                .unwrap();
            let journal = &read["objects"][0];
            match name {
                "signal" => assert!(
                    read["globals"]
                        .as_array()
                        .unwrap()
                        .contains(&json!([37, 0, 1]))
                ),
                "attribute" => assert!(journal["set"].as_array().unwrap().contains(&json!(4))),
                _ => assert_eq!(journal["properties"][0]["after"], json!([0, 1])),
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn lighthouse() -> anyhow::Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        let count = 8;
        crate::generated::adventure::run(&[
            dir.path().to_str().unwrap().into(),
            "0".into(),
            count.to_string(),
        ])?;
        for seed in 0..count {
            let case = dir.path().join(seed.to_string());
            let bin = case.join("signal.z3");
            let story = bin.to_str().unwrap();
            let mut route = std::fs::read_to_string(case.join("win.txt"))?
                .lines()
                .map(String::from)
                .collect::<Vec<_>>();
            let signal = route.pop().unwrap();
            let won = replay(story, route.clone(), &signal);
            assert!(
                won.contains("You have won") && won.contains("4 out of a possible 4"),
                "seed {seed}"
            );
            let wrong = if signal == "push red button" {
                "push green button"
            } else {
                "push red button"
            };
            assert!(replay(story, route.clone(), wrong).contains("The ferry is lost"));
            let model: serde_json::Value =
                serde_json::from_slice(&std::fs::read(case.join("reference.json"))?)?;
            route.extend(std::iter::repeat_n(
                "wait".into(),
                model["window"].as_u64().unwrap() as usize,
            ));
            let late = replay(story, route, &signal);
            assert!(late.contains("The ferry has passed") && !late.contains("You have won"));
        }
        Ok(())
    }

    #[test]
    #[ignore = "release CI with dfrotz"]
    fn victory_prefix() -> anyhow::Result<()> {
        let file = "target/zork1.z3";
        let result =
            crate::victory::report(&std::fs::read(file)?, "Inside the Barrow", Some(1024))?;
        let search = &result["search"];
        let score = search["score"].as_u64().unwrap();
        assert!(score >= 35);
        let path = search["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|cmd| cmd.as_str().unwrap().to_owned())
            .collect();
        let output = replay(file, path, "score");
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

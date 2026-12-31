//! Solver for Z-machine stories of versions 3 to 5, on the machine of dezorkify.
mod audit;
mod goal;
mod objects;
mod oracle;
mod parser;
mod plan;
mod script;
mod search;
mod study;
mod vm;
use anyhow::{Context, Result, bail, ensure};
use search::{Goal, Outcome, Policy, Search, Work, advance, play};
use std::{collections::BTreeSet, env, fs};
use vm::{Game, State, Vm};

const USAGE: &str = "usage: invisisolver STORY GOAL DEPTH [SEED [--world|--world-globals|--discovery|--guided] [--states=N] [--from=FILE] COMMAND ...]
       invisisolver STORY --parser [--ir=FILE] [--seed=N] [--from=FILE] [--aliases] [--pairs=none|profiles|active|all]
       invisisolver STORY --parser --bind=ACTOR:ACTION:DIRECT:INDIRECT [--ir=FILE] [--seed=N] [--from=FILE]
       invisisolver STORY --derive IR
       invisisolver STORY --interactions IR [OBJECT]
       invisisolver STORY --interact IR ORACLE DEPTH SEED BUDGET
       invisisolver STORY --compare ORACLE GRAPH
       invisisolver STORY --oracle MODEL RUN
       invisisolver STORY --audit IR COMMANDS SEED [PROBES] [--watch=HEX,...]
       invisisolver STORY --scaffold MODEL ORACLE DEPTH SEED BUDGET
       invisisolver STORY --execute MODEL ORACLE DEPTH SEED BUDGET
       invisisolver STORY --solve IR ORACLE DOMAIN DEPTH SEED BUDGET
       invisisolver STORY --causal MODEL ORACLE DEPTH SEED BUDGET
       invisisolver STORY --navigate MODEL ATOM DEPTH SEED BUDGET
       invisisolver STORY --explore[-once] MODEL ORACLE DEPTH SEED BUDGET
       invisisolver STORY --destination MODEL ORACLE DEPTH SEED BUDGET
       invisisolver STORY --explain-run MODEL ORACLE RUN
       invisisolver STORY --plan MODEL GOAL DEPTH SEED BUDGET
       invisisolver STORY --play SCRIPT [--seeds=A-B] [--trace] [--shuffle] [--order]
       invisisolver STORY --check GOALS COMMANDS
       invisisolver --evaluate SUITE POLICY";

/// How to search, and the commands to search with.
pub(crate) struct Options {
    pub policy: Policy,
    pub states: usize,
    pub prefix: Option<String>,
    pub commands: Vec<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut options = Self {
            policy: Policy::Exact,
            states: 50_000,
            prefix: None,
            commands: Vec::new(),
        };
        let flags = args.iter().take_while(|a| a.starts_with("--")).count();
        for flag in &args[..flags] {
            if let Some(path) = flag.strip_prefix("--from=") {
                ensure!(
                    options.prefix.replace(path.into()).is_none(),
                    "expected one command prefix"
                );
            } else if let Some(states) = flag.strip_prefix("--states=") {
                options.states = states.parse()?;
                ensure!(options.states > 0, "state limit must be positive");
            } else {
                options.policy = Policy::parse(&flag[2..])?;
            }
        }
        options.commands = args[flags..].to_vec();
        Ok(options)
    }
}

/// The non-empty lines of a file.
pub(crate) fn lines(path: &str) -> Result<Vec<String>> {
    let text = fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?;
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    Ok(lines.map(String::from).collect())
}

/// Search from a state and return the shortest route to the goal.
pub(crate) fn solve(
    game: &std::sync::Arc<Game>,
    seed: u32,
    goal: &Goal,
    depth: usize,
    start: State,
    options: &Options,
) -> Result<Vec<String>> {
    let search = Search {
        game,
        seed,
        goal,
        policy: options.policy,
        commands: &options.commands,
        states: options.states,
        budget: usize::MAX,
    };
    let route = search
        .route(start, depth, &mut Work::default())?
        .with_context(|| format!("no route within {depth} moves"))?;
    Ok(route)
}

/// The first prompt of a story, after the commands of a prefix.
pub(crate) fn begin(vm: &mut Vm, prefix: &[String]) -> Result<State> {
    let (neutral, watch) = (Goal::Pc(usize::MAX), BTreeSet::new());
    let mut outcome = advance(vm, &neutral, &watch)?.0;
    for (index, command) in prefix.iter().enumerate() {
        let Outcome::Next(state) = outcome else {
            bail!("story ended before command {}", index + 1)
        };
        outcome = play(vm, &state, command, &neutral, &watch)?.0;
    }
    match outcome {
        Outcome::Next(state) => Ok(state),
        _ => bail!("story ended before the search"),
    }
}

fn run(args: &[String]) -> Result<Vec<String>> {
    ensure!(args.len() >= 3, "{USAGE}");
    let story = fs::read(&args[0])?;
    let depth = args[2].parse()?;
    let seed = args.get(3).map(|s| s.parse()).transpose()?;
    let options = Options::parse(args.get(4..).unwrap_or_default())?;
    if args[1].starts_with("goals=") {
        return goal::search(&story, &args[1], depth, seed, &options);
    }
    let (game, seed) = (Game::new(&story)?, seed.unwrap_or(1));
    let prefix = options.prefix.as_deref().map(lines).transpose()?;
    let start = begin(&mut Vm::new(&game, seed), &prefix.unwrap_or_default())?;
    solve(&game, seed, &Goal::parse(&args[1])?, depth, start, &options)
}

pub fn cli() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [flag, suite, policy] if flag == "--evaluate" => study::run(suite, policy),
        [file, flag, rest @ ..] if flag == "--parser" => {
            println!("{}", parser::run(&fs::read(file)?, rest)?);
            Ok(())
        }
        [file, flag, ir, rest @ ..] if flag == "--interactions" && rest.len() <= 1 => {
            println!(
                "{}",
                plan::interactions(
                    &fs::read(file)?,
                    &serde_json::from_slice(&fs::read(ir)?)?,
                    rest.first().map(String::as_str)
                )?
            );
            Ok(())
        }
        [file, flag, ir] if flag == "--derive" => {
            println!(
                "{}",
                plan::derive(&fs::read(file)?, &fs::read_to_string(ir)?)?
            );
            Ok(())
        }
        [file, flag, oracle, graph] if flag == "--compare" => {
            println!(
                "{}",
                oracle::compare(
                    &fs::read(file)?,
                    &fs::read_to_string(oracle)?,
                    &fs::read_to_string(graph)?
                )?
            );
            Ok(())
        }
        [file, flag, model, run] if flag == "--oracle" => oracle::run(&fs::read(file)?, model, run),
        [file, flag, ir, commands, seed, rest @ ..] if flag == "--audit" => {
            audit::run(file, ir, commands, seed, rest)
        }
        [file, flag, model, oracle, run] if flag == "--explain-run" => {
            println!(
                "{}",
                oracle::scaffold::audit::explain(
                    &fs::read(file)?,
                    &fs::read_to_string(model)?,
                    &fs::read_to_string(oracle)?,
                    &fs::read_to_string(run)?
                )?
            );
            Ok(())
        }
        [file, flag, ir, oracle, domain, depth, seed, budget] if flag == "--solve" => {
            let report = oracle::solve::solve(
                &fs::read(file)?,
                &fs::read_to_string(ir)?,
                &fs::read_to_string(oracle)?,
                &fs::read_to_string(domain)?,
                depth.parse()?,
                seed.parse()?,
                budget.parse()?,
            )?;
            println!("{report}");
            ensure!(report["passed"] == true, "no verified plan");
            Ok(())
        }
        [file, flag, model, oracle, depth, seed, budget]
            if matches!(
                flag.as_str(),
                "--scaffold"
                    | "--execute"
                    | "--causal"
                    | "--destination"
                    | "--navigate"
                    | "--explore"
                    | "--explore-once"
                    | "--interact"
            ) =>
        {
            let story = fs::read(file)?;
            let specification = if flag == "--navigate" {
                serde_json::json!({
                    "version":2, "story_sha256":Game::new(&story)?.program.story().sha256(),
                    "milestones":[{"id":"destination","reach":oracle}],
                    "require":"destination","win":oracle,"never":"death"
                })
                .to_string()
            } else {
                fs::read_to_string(oracle)?
            };
            let report = oracle::scaffold::solve(
                &story,
                &fs::read_to_string(model)?,
                &specification,
                depth.parse()?,
                seed.parse()?,
                budget.parse()?,
                match flag.as_str() {
                    "--causal" => oracle::scaffold::Mode::Causal,
                    "--interact" => oracle::scaffold::Mode::Interact,
                    "--explore-once" => oracle::scaffold::Mode::ExploreOnce,
                    "--explore" => oracle::scaffold::Mode::Explore,
                    "--destination" | "--navigate" => oracle::scaffold::Mode::Destination,
                    "--execute" => oracle::scaffold::Mode::Execute,
                    _ => oracle::scaffold::Mode::Scaffold,
                },
            )?;
            println!("{report}");
            ensure!(
                report["passed"] == true,
                "{flag} did not reach a verified win"
            );
            Ok(())
        }
        [file, flag, model, goal, depth, seed, budget] if flag == "--plan" => {
            let route = plan::solve(
                &fs::read(file)?,
                &fs::read_to_string(model)?,
                goal,
                depth.parse()?,
                seed.parse()?,
                budget.parse()?,
            )?;
            println!("goal reached: {}", route.join(" / "));
            Ok(())
        }
        [file, flag, rest @ ..] if flag == "--check" => goal::check(&fs::read(file)?, rest),
        [file, flag, rest @ ..] if flag == "--play" => script::run(&fs::read(file)?, rest),
        _ => {
            let route = run(&args)?;
            println!("goal reached: {}", route.join(" / "));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(
        story: &str,
        goal: &str,
        depth: usize,
        seed: u32,
        rest: &[&str],
    ) -> Result<Vec<String>> {
        let mut args = vec![
            story.to_owned(),
            goal.to_owned(),
            depth.to_string(),
            seed.to_string(),
        ];
        args.extend(rest.iter().map(|s| s.to_string()));
        run(&args)
    }

    #[test]
    fn route_for_seed_across_worker_counts() {
        for (seed, side) in [(1, "left"), (123456, "right")] {
            for threads in [1, 4] {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap();
                let found = pool.install(|| {
                    route(
                        "target/puzzle.z3",
                        "VICTORY",
                        2,
                        seed,
                        &["start", "left", "right"],
                    )
                });
                assert_eq!(found.unwrap(), ["start", side]);
            }
        }
    }
}

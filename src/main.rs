use anyhow::{Result, bail, ensure};
use encrusted_heart::{
    instruction::Opcode,
    options::Options,
    traits::{TextStyle, UI},
    zmachine::{Prompt, Step, Zmachine},
};
use rayon::prelude::*;
use std::{collections::HashSet, env, fs, sync::Arc, time::Instant};

#[derive(Default)]
struct Output(String);
impl UI for Output {
    fn print(&mut self, text: &str, _: TextStyle) {
        self.0.push_str(text);
    }
    fn print_object(&mut self, text: &str) {
        self.0.push_str(text);
    }
    fn debug(&mut self, _: &str) {}
    fn set_status_bar(&mut self, _: &str, _: &str) {}
}

type Vm = Zmachine<Output>;
type State = Arc<Prompt>;

fn machine(story: &[u8], seed: u32) -> Vm {
    let mut options = Options::default();
    options.rand_seed[0] = seed;
    Vm::new(story.to_vec(), Output::default(), options)
}

enum Goal {
    Text(String),
    Pc(usize),
}

impl Goal {
    fn parse(s: &str) -> Result<Self> {
        ensure!(!s.is_empty(), "empty goal");
        Ok(match s.strip_prefix('@') {
            Some(pc) => Self::Pc(usize::from_str_radix(pc, 16)?),
            None => Self::Text(s.to_owned()),
        })
    }
}

enum Outcome {
    Hit,
    Next(State),
    End,
}

fn advance(vm: &mut Vm, goal: &Goal, trace: bool) -> Result<Outcome> {
    let mut count = 0;
    let mut hit = false;
    let step = vm.run_until(|i| {
        count += 1;
        hit = matches!(goal, Goal::Pc(pc) if i.addr == *pc);
        if trace && (hit || matches!(i.opcode, Opcode::VAR_231 | Opcode::VAR_228)) {
            eprintln!("pc={:x} {i}", i.addr);
        }
        hit || count > 1_000_000
    });
    let text = std::mem::take(&mut vm.ui.0);
    if trace {
        println!("{text}");
    }
    ensure!(hit || step.is_some(), "instruction budget exceeded");
    if hit || matches!(goal, Goal::Text(s) if text.contains(s)) {
        Ok(Outcome::Hit)
    } else if step == Some(Step::ReadLine) {
        if trace {
            eprintln!("status={:?}", vm.get_status());
        }
        Ok(Outcome::Next(Arc::new(vm.prompt())))
    } else {
        Ok(Outcome::End)
    }
}

fn play(vm: &mut Vm, state: &Prompt, action: &str, goal: &Goal, trace: bool) -> Result<Outcome> {
    vm.resume_prompt(state);
    vm.handle_input(action.to_owned());
    advance(vm, goal, trace)
}

struct Node {
    state: State,
    parent: Option<(usize, usize)>,
}

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Exact(State),
    World(u16, Vec<u8>),
}

fn key(state: &State, world: bool) -> Result<Key> {
    if !world {
        return Ok(Key::Exact(state.clone()));
    }
    let mem = &state.memory;
    let word = |at: usize| -> Result<u16> {
        let bytes = mem
            .get(at..at + 2)
            .ok_or_else(|| anyhow::anyhow!("invalid V3 table"))?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    };
    let room = word(word(12)? as usize)?;
    let objects = word(10)? as usize + 31 * 2;
    let end = word(objects + 7)? as usize;
    ensure!(
        end > objects && end <= mem.len() && (end - objects).is_multiple_of(9),
        "unsupported object layout"
    );
    Ok(Key::World(room, mem[objects..end].to_vec()))
}

struct Search {
    world: bool,
    workers: Vec<Vm>,
    actions: Vec<String>,
    goal: Goal,
}

impl Search {
    fn plan(&mut self, start: State, depth: usize) -> Result<Vec<usize>> {
        let begin = Instant::now();
        let mut seen = HashSet::from([key(&start, self.world)?]);
        let mut nodes = vec![Node {
            state: start,
            parent: None,
        }];
        let mut first = 0;
        let mut tried = 0;
        let width = self.actions.len();
        let workers = self.workers.len();
        for level in 1..=depth {
            let end = nodes.len();
            if first == end {
                break;
            }
            let edges = (end - first) * width;
            for base in (0..edges).step_by(workers * 64) {
                let n = (edges - base).min(workers * 64);
                let chunks = self
                    .workers
                    .par_iter_mut()
                    .enumerate()
                    .map(|(id, vm)| {
                        let from = base + n * id / workers;
                        let to = base + n * (id + 1) / workers;
                        (from..to)
                            .map(|edge| {
                                let node = &nodes[first + edge / width];
                                play(
                                    vm,
                                    &node.state,
                                    &self.actions[edge % width],
                                    &self.goal,
                                    false,
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                tried += n;
                eprintln!(
                    "depth={level}/{depth} edges={}/{edges} states={} total={tried} {:.0} moves/s",
                    base + n,
                    nodes.len(),
                    tried as f64 / begin.elapsed().as_secs_f64()
                );
                for (edge, result) in (base..).zip(chunks.into_iter().flatten()) {
                    let mut parent = first + edge / width;
                    let action = edge % width;
                    match result? {
                        Outcome::Hit => {
                            let mut path = vec![action];
                            while let Some((prev, a)) = nodes[parent].parent {
                                path.push(a);
                                parent = prev;
                            }
                            path.reverse();
                            return Ok(path);
                        }
                        Outcome::Next(state)
                            if level < depth && seen.insert(key(&state, self.world)?) =>
                        {
                            ensure!(nodes.len() < 50_000, "state budget exceeded");
                            nodes.push(Node {
                                state,
                                parent: Some((parent, action)),
                            });
                        }
                        _ => {}
                    }
                }
            }
            first = end;
        }
        bail!("no route within {depth} moves")
    }
}

fn solve(
    story: &[u8],
    goal: Goal,
    depth: usize,
    seed: u32,
    commands: Vec<String>,
) -> Result<Vec<String>> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected a V3 story");
    let mut live = machine(story, seed);
    let mut expected = machine(story, 1);
    let mut actual = advance(&mut live, &goal, true)?;
    let mut predicted = advance(&mut expected, &goal, false)?;
    let world = commands.first().is_some_and(|s| s == "--world");
    let templates = &commands[usize::from(world)..];
    let dictionary = live
        .get_dictionary()
        .into_iter()
        .filter(|s| !s.is_empty() && s.is_ascii())
        .collect::<Vec<_>>();
    let mut actions = Vec::new();
    for template in templates {
        ensure!(template.is_ascii(), "commands must be ASCII");
        if template.contains('*') {
            actions.extend(dictionary.iter().map(|word| template.replace('*', word)));
        } else {
            actions.push(template.clone());
        }
    }
    if templates.is_empty() {
        actions = dictionary;
    }
    ensure!(!actions.is_empty(), "no commands");
    let mut search = Search {
        world,
        workers: (0..rayon::current_num_threads())
            .map(|_| machine(story, 1))
            .collect(),
        actions,
        goal,
    };
    let mut route = Vec::new();
    let mut plan = Vec::new();
    loop {
        let state = match actual {
            Outcome::Hit => return Ok(route),
            Outcome::Next(s) => s,
            Outcome::End => bail!("live run ended before goal"),
        };
        let remaining = depth - route.len();
        ensure!(remaining > 0, "live move budget exhausted");
        if !matches!(&predicted, Outcome::Next(p) if p.same_world(&state)) {
            eprintln!("diverged, replanning");
            plan.clear();
            predicted = Outcome::Next(state.clone());
        }
        let Outcome::Next(p) = predicted else {
            unreachable!()
        };
        if plan.is_empty() {
            plan = search.plan(p.clone(), remaining)?;
            plan.reverse();
        }
        let command = &search.actions[plan.pop().unwrap()];
        println!("> {command}");
        route.push(command.clone());
        predicted = play(&mut expected, &p, command, &search.goal, false)?;
        actual = play(&mut live, &state, command, &search.goal, true)?;
    }
}

fn run(args: &[String]) -> Result<Vec<String>> {
    ensure!(
        args.len() >= 3,
        "usage: invisisolver STORY GOAL DEPTH [LIVE_SEED [--world] [COMMAND ...]]"
    );
    solve(
        &fs::read(&args[0])?,
        Goal::parse(&args[1])?,
        args[2].parse()?,
        args.get(3).map_or(Ok(1), |s| s.parse())?,
        args.get(4..).unwrap_or_default().to_vec(),
    )
}

fn main() -> Result<()> {
    let route = run(&env::args().skip(1).collect::<Vec<_>>())?;
    println!("goal reached: {}", route.join(" / "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puzzle() -> Vec<u8> {
        fs::read("target/puzzle.z3").unwrap()
    }

    #[test]
    fn replan_on_local_variable_change() {
        for (seed, side) in [(1, "left"), (123456, "right")] {
            for threads in [1, 4] {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap();
                let route = pool
                    .install(|| {
                        run(&[
                            "target/puzzle.z3".into(),
                            "VICTORY".into(),
                            "2".into(),
                            seed.to_string(),
                            "*".into(),
                        ])
                    })
                    .unwrap();
                assert_eq!(route, ["start", side]);
            }
        }
    }

    #[test]
    fn restore_includes_stack_and_generator() {
        let mut vm = machine(&puzzle(), 1);
        let goal = Goal::parse("VICTORY").unwrap();
        let Outcome::Next(root) = advance(&mut vm, &goal, false).unwrap() else {
            panic!()
        };
        let Outcome::Next(next) = play(&mut vm, &root, "start", &goal, false).unwrap() else {
            panic!()
        };
        assert!(matches!(
            play(&mut vm, &next, "right", &goal, false).unwrap(),
            Outcome::End
        ));
        assert!(matches!(
            play(&mut vm, &next, "left", &goal, false).unwrap(),
            Outcome::Hit
        ));
        let mut other = machine(&puzzle(), 123456);
        let Outcome::Next(repeated) = play(&mut other, &root, "start", &goal, false).unwrap()
        else {
            panic!()
        };
        assert_eq!(next, repeated);
        assert!(key(&root, false).unwrap() != key(&next, false).unwrap());
        assert!(key(&root, true).unwrap() == key(&next, true).unwrap());
    }

    #[test]
    fn breakpoint_and_bounds() {
        let story = puzzle();
        let initial = u16::from_be_bytes([story[6], story[7]]);
        let goal = Goal::parse(&format!("@{initial:x}")).unwrap();
        assert!(solve(&story, goal, 0, 1, vec![]).unwrap().is_empty());
        let goal = || Goal::parse("VICTORY").unwrap();
        assert!(solve(&story, goal(), 1, 1, vec![]).is_err());
        assert!(
            solve(
                &story,
                goal(),
                2,
                1,
                vec!["--world".into(), "start".into(), "left".into()]
            )
            .is_err()
        );
        assert!(solve(&[], goal(), 2, 1, vec![]).is_err());
        assert!(run(&[]).is_err());
        assert!(Goal::parse("@zz").is_err());
    }
}

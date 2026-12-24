//! Fresh-start search over unordered, potentially transient conjunctions.
mod access;
use crate::{
    Generator, Goal, Novelty, Outcome, State, World, advance, entry, frotz, machine, parent, play,
};
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
    fs,
    time::Instant,
};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Fact {
    Parent(u8, u8),
    Attribute(u8, u8, bool),
    Global(u8, u16),
}

impl Fact {
    fn valid(&self, count: usize) -> bool {
        let object = |id: u8| id > 0 && usize::from(id) <= count;
        match *self {
            Self::Parent(id, to) => object(id) && (to == 0 || object(to)),
            Self::Attribute(id, bit, _) => object(id) && bit < 32,
            Self::Global(slot, _) => slot < 240,
        }
    }

    fn holds(&self, m: &[u8]) -> bool {
        match *self {
            Self::Parent(id, to) => parent(m, id) == to,
            Self::Attribute(id, bit, set) => {
                (m[entry(m, id) + usize::from(bit / 8)] & (128 >> (bit % 8)) != 0) == set
            }
            Self::Global(slot, value) => {
                let at = usize::from(u16::from_be_bytes([m[12], m[13]])) + 2 * usize::from(slot);
                m[at..at + 2] == value.to_be_bytes()
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    story_sha256: String,
    actors: bool,
    terminal_pc: usize,
    goals: BTreeMap<String, Vec<Fact>>,
    inference: Option<Inference>,
    access: Option<access::Map>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inference {
    supports: Vec<Fact>,
    bindings: crate::victory::Bindings,
    loads: Vec<Load>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Load {
    actor: u8,
    target: u8,
    property: u8,
    excluded: u8,
    limit: u8,
}

impl Load {
    fn valid(&self, count: usize) -> bool {
        Fact::Parent(self.target, self.actor).valid(count)
            && self.actor != 0
            && (1..32).contains(&self.property)
            && self.excluded < 32
            && self.limit < 240
    }

    fn deficit(&self, mem: &[u8], world: &World) -> Option<usize> {
        if u16::from(parent(mem, self.target)) != world.room || world.room == 0 {
            return None;
        }
        let at = usize::from(u16::from_be_bytes([mem[12], mem[13]])) + 2 * usize::from(self.limit);
        let limit = usize::from(u16::from_be_bytes([mem[at], mem[at + 1]]));
        let mut total = 0;
        let mut stack = vec![self.actor, self.target];
        let mut seen = [false; 256];
        seen[self.actor as usize] = true;
        seen[self.target as usize] = true;
        while let Some(id) = stack.pop() {
            let data = crate::score::prop(mem, id, self.property).unwrap_or_else(|| {
                let at = usize::from(u16::from_be_bytes([mem[10], mem[11]]))
                    + 2 * (self.property as usize - 1);
                &mem[at..at + 2]
            });
            total += match data {
                [a] => usize::from(*a),
                [a, b, ..] => usize::from(u16::from_be_bytes([*a, *b])),
                _ => 0,
            };
            let mut child = mem[entry(mem, id) + 6];
            while child != 0 {
                let obj = world
                    .objects
                    .as_chunks::<9>()
                    .0
                    .get(usize::from(child) - 1)?;
                if seen[child as usize] {
                    return None;
                }
                seen[child as usize] = true;
                if obj[(self.excluded / 8) as usize] & (128 >> (self.excluded % 8)) == 0 {
                    stack.push(child);
                }
                child = obj[5];
            }
        }
        Some(total.saturating_sub(limit))
    }
}

impl Task {
    fn evaluate(&self, mem: &[u8], mut mask: u64) -> (u64, usize) {
        let mut partial = 0;
        for (i, group) in self.goals.values().enumerate() {
            if mask & (1 << i) != 0 {
                continue;
            }
            let count = group.iter().filter(|f| f.holds(mem)).count();
            if count == group.len() {
                mask |= 1 << i;
            } else {
                partial += count;
            }
        }
        (mask, partial)
    }

    fn names(&self, mask: u64) -> Vec<&String> {
        self.goals
            .keys()
            .enumerate()
            .filter_map(|(i, k)| (mask & (1 << i) != 0).then_some(k))
            .collect()
    }
}

struct Step {
    previous: usize,
    command: String,
    mask: u64,
    depth: usize,
}

fn path(steps: &[Step], mut i: usize) -> Vec<&str> {
    let mut commands = Vec::new();
    while i != 0 {
        commands.push(steps[i].command.as_str());
        i = steps[i].previous;
    }
    commands.reverse();
    commands
}

type Priority = (u32, bool, Option<Reverse<usize>>, usize);

#[derive(Default)]
struct Frontier {
    queue: BinaryHeap<(Priority, Reverse<usize>, Reverse<usize>)>,
    live: HashMap<usize, (State, bool)>,
    novelty: HashMap<(u64, u16), Novelty>,
    subsets: HashSet<(u64, usize, Vec<usize>)>,
    deficits: HashMap<(u64, u8), usize>,
    deferred: HashMap<usize, Vec<String>>,
    waits: HashSet<(u64, u16)>,
}

impl Frontier {
    fn push(&mut self, i: usize, step: &Step, state: State, wait_only: bool, priority: Priority) {
        self.queue.push((priority, Reverse(step.depth), Reverse(i)));
        self.live.insert(i, (state, wait_only));
    }
}

fn actions(generator: &Generator, state: &State) -> Vec<String> {
    let mut commands = generator.commands(state);
    if let (Some(grammar), Some(actor)) = (&generator.grammar, generator.expedition) {
        let mem = &state.memory;
        let container = parent(mem, actor);
        if container != 0
            && let Some(noun) = grammar.noun(mem, container)
        {
            commands.push(format!("get out of {noun}"));
        }
    }
    commands
}

pub(crate) fn run(story: &[u8], args: &[String]) -> Result<()> {
    let [file, mode, limit, depth, seed] = args else {
        bail!("--puzzles FILE flat|milestones|subsets|inferred|access PROBES DEPTH SEED")
    };
    let budget = limit.parse::<usize>()?;
    let depth = depth.parse::<usize>()?;
    let seed = seed.parse::<u32>()?;
    let task: Task = serde_json::from_slice(&fs::read(file)?)?;
    let count = World::read(story)?.objects.len() / 9;
    ensure!(
        matches!(
            mode.as_str(),
            "flat" | "milestones" | "subsets" | "inferred" | "access"
        ) && seed > 0
            && budget > 0
            && depth > 0,
        "invalid search bounds or policy"
    );
    ensure!(
        task.story_sha256 == format!("{:x}", Sha256::digest(story))
            && task.terminal_pc < story.len(),
        "wrong story or terminal"
    );
    ensure!(
        (1..=64).contains(&task.goals.len())
            && task
                .goals
                .values()
                .all(|g| !g.is_empty() && g.iter().all(|f| f.valid(count))),
        "invalid goal set"
    );
    let guided = mode != "flat";
    let routes = if mode == "access" {
        let graph = task
            .access
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("missing access map"))?;
        ensure!(graph.valid(count), "invalid access map");
        Some(graph)
    } else {
        None
    };
    let inference = if mode == "inferred" || routes.is_some() {
        Some(
            task.inference
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("compile the task with tools.puzzle_ir"))?,
        )
    } else {
        None
    };
    let scored = u64::MAX >> (64 - task.goals.len());
    if let Some(rules) = inference {
        ensure!(
            rules.supports.len() + task.goals.len() <= 64
                && rules.supports.iter().all(|f| f.valid(count))
                && rules.loads.iter().all(|l| l.valid(count)),
            "invalid inference"
        );
    }
    let mut vm = machine(story, seed);
    frotz::configure(&mut vm, seed);
    let generator = Generator::from_story(
        story,
        &vm,
        Some(if task.actors { "--actors" } else { "--explore" }),
    )?;
    let goal = Goal::Pc(task.terminal_pc);
    let Outcome::Next(root) = advance(&mut vm, &goal, false)? else {
        bail!("missing initial prompt")
    };
    let initial = World::read(&root.memory)?;
    ensure!(
        task.evaluate(&root.memory, 0).0 == 0,
        "goal already true at boot"
    );
    let mut steps = vec![Step {
        previous: 0,
        command: String::new(),
        mask: 0,
        depth: 0,
    }];
    let mut frontier = Frontier::default();

    frontier
        .novelty
        .entry((0, 0))
        .or_insert_with(|| Novelty::new(false))
        .admit(&initial, &initial);
    if guided {
        frontier
            .novelty
            .entry((0, initial.room))
            .or_insert_with(|| Novelty::new(false))
            .admit(&initial, &initial);
    }
    frontier.push(0, &steps[0], root.clone(), false, (0, true, None, 0));
    let mut best = 0;
    let mut found = 0;
    let mut witnesses = Vec::new();
    let mut probes = 0usize;
    let mut errors = 0;
    let mut atoms = task
        .goals
        .values()
        .map(|g| vec![false; g.len()])
        .collect::<Vec<_>>();
    let mut won = false;
    let trace = std::env::var_os("INVISISOLVER_TRACE").is_some();
    let start = Instant::now();
    'search: while let Some((mut priority, _, Reverse(index))) = frontier.queue.pop() {
        let (state, waiting) = frontier.live.remove(&index).unwrap();
        let previous = steps[index].mask;
        let level = steps[index].depth + 1;
        let options = if let Some(rest) = frontier.deferred.remove(&index) {
            rest
        } else {
            let mut options = if waiting {
                vec![]
            } else {
                actions(&generator, &state)
            };
            if !waiting
                && let (Some(rules), Some(grammar)) = (inference, &generator.grammar)
                && !rules.bindings.is_empty()
            {
                let mut extra = Vec::new();
                grammar.guarded(&state.memory, &rules.bindings, &mut extra);
                for cmd in extra {
                    if !options.contains(&cmd) {
                        options.push(cmd);
                    }
                }
            }
            if steps[index].command == "wait"
                || frontier.waits.insert((
                    if guided { previous } else { 0 },
                    World::read(&state.memory)?.room,
                ))
            {
                options.push("wait".into());
            }
            if !waiting && let Some(graph) = routes {
                let focus =
                    graph.preferred(&task, &generator, &state.memory, previous, &options)?;
                if !focus.is_empty() && focus.len() < options.len() {
                    let (preferred, rest) =
                        options.into_iter().partition(|cmd| focus.contains(cmd));
                    priority.1 = false;
                    frontier.deferred.insert(index, rest);
                    frontier.push(index, &steps[index], state.clone(), false, priority);
                    options = preferred;
                }
            }
            options
        };
        if trace && !waiting {
            eprintln!(
                "expand room={} path={:?} options={options:?}",
                World::read(&state.memory)?.room,
                path(&steps, index)
            );
        }
        for command in options {
            if probes == budget {
                break 'search;
            }
            probes += 1;
            if probes.is_power_of_two() || probes == budget {
                eprintln!(
                    "probes={probes}/{budget} achieved={} {:.0} probes/s",
                    (steps[best].mask & scored).count_ones(),
                    probes as f64 / start.elapsed().as_secs_f64()
                );
            }
            let next = match play(&mut vm, &state, &command, &goal, false) {
                Ok(Outcome::Next(next)) => next,
                Ok(Outcome::Hit) => {
                    best = steps.len();
                    steps.push(Step {
                        previous: index,
                        command,
                        mask: previous,
                        depth: level,
                    });
                    won = true;
                    break 'search;
                }
                Ok(Outcome::End) => continue,
                Err(error) => {
                    if trace {
                        eprintln!("error {command}: {error}");
                    }
                    errors += 1;
                    continue;
                }
            };
            for (group, observed) in task.goals.values().zip(&mut atoms) {
                for (fact, hit) in group.iter().zip(observed) {
                    *hit = *hit || fact.holds(&next.memory);
                }
            }
            let (mut mask, partial) = task.evaluate(&next.memory, previous);
            if let Some(rules) = inference {
                for (i, fact) in rules.supports.iter().enumerate() {
                    if fact.holds(&next.memory) {
                        mask |= 1 << (task.goals.len() + i);
                    }
                }
            }
            let history = if guided { mask } else { 0 };
            let world = World::read(&next.memory)?;
            let mut novel = frontier
                .novelty
                .entry((
                    history,
                    if guided && command == "wait" {
                        world.room
                    } else {
                        0
                    },
                ))
                .or_insert_with(|| Novelty::new(false))
                .admit(&initial, &world);
            if matches!(mode.as_str(), "subsets" | "inferred" | "access") && partial > 0 {
                for (i, group) in task.goals.values().enumerate() {
                    if group.len() < 2 || mask & (1 << i) != 0 {
                        continue;
                    }
                    let held: Vec<_> = group
                        .iter()
                        .enumerate()
                        .filter_map(|(j, fact)| fact.holds(&next.memory).then_some(j))
                        .collect();
                    if !held.is_empty() {
                        novel |= frontier.subsets.insert((mask, i, held));
                    }
                }
            }
            let mut capacity = None;
            if let Some(rules) = inference {
                for load in &rules.loads {
                    if let Some(deficit) = load.deficit(&next.memory, &world) {
                        let best = frontier
                            .deficits
                            .entry((history, load.target))
                            .or_insert(usize::MAX);
                        if deficit < *best {
                            *best = deficit;
                            novel = true;
                        }
                        capacity = capacity.max(Some(Reverse(deficit)));
                    }
                }
            }
            let wait_only = !novel && command == "wait";
            let keep = (novel || wait_only) && level < depth;
            if trace && !waiting {
                let mut facts = Vec::new();
                for (name, group) in &task.goals {
                    for (i, fact) in group.iter().enumerate() {
                        if fact.holds(&next.memory) {
                            facts.push(format!("{name}[{i}]"));
                        }
                    }
                }
                eprintln!(
                    "probe={probes} command={command:?} novel={novel} keep={keep} partial={partial} facts={facts:?}"
                );
            }
            let better = (mask & scored).count_ones() > (steps[best].mask & scored).count_ones()
                || ((mask & scored).count_ones() == (steps[best].mask & scored).count_ones()
                    && level < steps[best].depth);
            if !keep && !better && mask & scored & !found == 0 {
                continue;
            }
            let id = steps.len();
            steps.push(Step {
                previous: index,
                command,
                mask,
                depth: level,
            });
            if mask & scored & !found != 0 {
                witnesses.push(id);
                found |= mask & scored;
            }
            if better {
                best = id;
            }
            if keep {
                frontier.push(
                    id,
                    &steps[id],
                    next,
                    wait_only,
                    (
                        history.count_ones(),
                        true,
                        capacity,
                        if guided { partial } else { 0 },
                    ),
                );
            }
        }
    }
    let absent = task
        .goals
        .keys()
        .zip(atoms)
        .map(|(name, seen)| {
            (
                name,
                seen.iter()
                    .enumerate()
                    .filter_map(|(i, &hit)| (!hit).then_some(i))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let witnesses = witnesses
        .into_iter()
        .map(|i| json!({"achieved":task.names(steps[i].mask),"commands":path(&steps,i)}))
        .collect::<Vec<_>>();
    println!(
        "{}",
        json!({"story_sha256":task.story_sha256,"seed":seed,"policy":mode,"terminal":won,"probes":probes,"errors":errors,"retained":steps.len(),"achieved":task.names(steps[best].mask),"commands":path(&steps,best),"reached":task.names(found),"witnesses":witnesses,"unseen_atoms":absent})
    );
    Ok(())
}

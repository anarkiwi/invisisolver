mod actors;
mod analyze;
mod budget;
mod causal;
pub mod debug;
mod delta;
mod deps;
pub mod dis;
mod evolve;
mod frotz;
mod grammar;
mod graph;
mod guided;
mod index;
mod ir;
mod lift;
mod novelty;
mod oracle;
mod policy;
pub mod probe;
mod provenance;
mod puzzles;
mod quotient;
mod relations;
mod score;
mod study;
mod syntax;
mod treasure;
mod victory;
use anyhow::{Result, bail, ensure};
use encrusted_heart::{
    instruction::Opcode,
    options::Options,
    traits::{TextStyle, UI},
    zmachine::{ProjectedPrompt, Prompt, Step, Zmachine},
};
use novelty::{Novelty, World};
use rayon::prelude::*;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    sync::Arc,
    time::Instant,
};

use treasure::{Progress, Treasures};

#[derive(Default)]
pub struct Output(pub String);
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

pub type Vm = Zmachine<Output>;
type State = Arc<Prompt>;

pub fn machine(story: &[u8], seed: u32) -> Vm {
    let mut options = Options::default();
    options.rand_seed[0] = seed;
    Vm::new(story.to_vec(), Output::default(), options)
}

fn entry(mem: &[u8], id: u8) -> usize {
    u16::from_be_bytes([mem[10], mem[11]]) as usize + 62 + 9 * (id as usize - 1)
}

fn parent(mem: &[u8], id: u8) -> u8 {
    mem[entry(mem, id) + 4]
}

fn inventory_flags(mem: &[u8], player: u8) -> u32 {
    let mut flags = 0;
    let mut item = mem[entry(mem, player) + 6];
    for _ in 0..u8::MAX {
        if item == 0 {
            break;
        }
        let at = entry(mem, item);
        flags |= u32::from_be_bytes(mem[at..at + 4].try_into().unwrap());
        item = mem[at + 5];
    }
    flags
}

enum Goal {
    In(String),
    Text(String),
    Room(String),
    Pc(usize),
    Deposit(usize),
}

impl Goal {
    fn parse(s: &str) -> Result<Self> {
        ensure!(!s.is_empty(), "empty goal");
        if let Some(spec) = s.strip_prefix("in=").or_else(|| s.strip_prefix("state=")) {
            return Ok(Self::In(spec.into()));
        }
        if let Some(count) = s.strip_prefix("deposit=") {
            let count = count.parse()?;
            ensure!(count > 0, "expected a positive deposit count");
            return Ok(Self::Deposit(count));
        }
        if let Some(name) = s.strip_prefix("room=") {
            return Ok(Self::Room(name.into()));
        }
        Ok(match s.strip_prefix('@') {
            Some(pc) => Self::Pc(usize::from_str_radix(pc, 16)?),
            None => Self::Text(s.to_owned()),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Hit,
    Next(State),
    End,
}

fn advance(vm: &mut Vm, goal: &Goal, trace: bool) -> Result<Outcome> {
    Ok(advance_output(vm, goal, trace)?.0)
}

fn advance_output(vm: &mut Vm, goal: &Goal, trace: bool) -> Result<(Outcome, String)> {
    observe_output(vm, goal, trace, |_| {})
}

fn observe_output(
    vm: &mut Vm,
    goal: &Goal,
    trace: bool,
    mut observe: impl FnMut(usize),
) -> Result<(Outcome, String)> {
    let mut count = 0;
    let mut hit = false;
    let step = vm.run_until(|i| {
        observe(i.addr);
        count += 1;
        hit = matches!(goal, Goal::Pc(pc) if i.addr == *pc);
        if trace && (hit || matches!(i.opcode, Opcode::VAR_231 | Opcode::VAR_228)) {
            eprintln!("pc={:x} {i}", i.addr);
        }
        hit || count > 1_000_000
    })?;
    let text = std::mem::take(&mut vm.ui.0);
    if trace {
        println!("{text}");
    }
    ensure!(hit || step.is_some(), "instruction budget exceeded");
    if hit || matches!(goal, Goal::Text(s) if text.contains(s)) {
        Ok((Outcome::Hit, text))
    } else if step == Some(Step::ReadLine) {
        if matches!(goal, Goal::Room(name) if vm.get_current_room().1==*name) {
            return Ok((Outcome::Hit, text));
        }
        if trace {
            eprintln!("status={:?}", vm.get_status());
        }
        Ok((Outcome::Next(Arc::new(vm.prompt())), text))
    } else {
        Ok((Outcome::End, text))
    }
}

fn play(vm: &mut Vm, state: &Prompt, action: &str, goal: &Goal, trace: bool) -> Result<Outcome> {
    vm.resume_prompt(state);
    vm.handle_input(action.to_owned());
    advance(vm, goal, trace)
}

struct Node {
    state: State,
    parent: Option<(usize, String)>,
}

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Exact(State),
    Projected(Box<ProjectedPrompt>),
    World(u16, Vec<u8>),
}

fn key(state: &State, mode: Mode, offsets: &oracle::refine::Projection) -> Result<Key> {
    if !matches!(mode, Mode::World | Mode::WorldGlobals) {
        return Ok(Key::Exact(state.clone()));
    }
    let view = World::read(&state.memory)?;
    if mode == Mode::WorldGlobals {
        let base = u16::from_be_bytes([state.memory[12], state.memory[13]]) as usize;
        let globals = state
            .memory
            .get(base..base + 240 * 2)
            .ok_or_else(|| anyhow::anyhow!("invalid V3 globals table"))?;
        return Ok(Key::Projected(Box::new(
            state.projected_key([view.objects, globals].concat()),
        )));
    }
    let mut bytes = view.objects.to_vec();
    for &addr in offsets.get(&view.room).into_iter().flatten() {
        bytes.push(
            *state
                .memory
                .get(addr)
                .ok_or_else(|| anyhow::anyhow!("invalid offset {addr}"))?,
        );
    }
    Ok(Key::World(view.room, bytes))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Exact,
    World,
    WorldGlobals,
    WidthOne,
    WidthTwo,
    Iterated,
}

struct Search {
    offsets: oracle::refine::Projection,
    state_limit: usize,
    causal: Option<causal::Plan>,
    generator: Generator,
    relations: Option<relations::Relations>,
    treasures: Option<Treasures>,
    mode: Mode,
    workers: Vec<Vm>,
    goal: Goal,
}

struct Generator {
    prompt_words: victory::PromptWords,
    actors: Option<actors::Actors>,
    actions: Vec<String>,
    grammar: Option<grammar::Grammar>,
    expedition: Option<u8>,
}

impl Generator {
    fn from_story(story: &[u8], live: &Vm, generator: Option<&str>) -> Result<Self> {
        let actors = (generator == Some("--actors"))
            .then(|| actors::Actors::parse(story, live))
            .transpose()?;
        let grammar = matches!(generator, Some("--explore" | "--zil"))
            .then(|| grammar::Grammar::parse(story, live.entries()))
            .transpose()?;
        let expedition = if generator == Some("--explore") {
            Some(causal::player(story, live)?.ok_or_else(|| anyhow::anyhow!("no player object"))?)
        } else {
            None
        };
        Ok(Self {
            actors,
            grammar,
            expedition,
            prompt_words: Default::default(),
            actions: Vec::new(),
        })
    }
    fn commands(&self, state: &State) -> Vec<String> {
        let mut actions = self
            .grammar
            .as_ref()
            .map_or_else(Vec::new, |g| match self.expedition {
                Some(player) => g.expedition(&state.memory, player),
                None => g.actions(&state.memory),
            });
        if let Some(a) = &self.actors {
            actions.extend(a.actions(&state.memory));
        }
        actions.extend_from_slice(&self.actions);
        self.with_prompt_words(state, actions)
    }

    fn with_prompt_words(&self, state: &State, mut actions: Vec<String>) -> Vec<String> {
        if let Some(words) = self.prompt_words.get(&state.pc) {
            for word in words {
                if !actions.contains(word) {
                    actions.push(word.clone());
                }
            }
        }
        actions
    }
}

impl Search {
    fn progress(&self, state: &Prompt) -> Progress {
        self.treasures.as_ref().map_or_else(Progress::default, |t| {
            t.progress(
                &state.memory,
                self.generator.grammar.as_ref().map_or(0, |g| g.on_mask),
            )
        })
    }

    fn context(&self, state: &Prompt, progress: Progress) -> (Progress, u32, Vec<u8>) {
        let equipment =
            if let (Some(player), Some(g)) = (self.generator.expedition, &self.generator.grammar) {
                inventory_flags(&state.memory, player) & (g.on_mask | g.weapon_mask)
            } else {
                0
            };
        (
            progress,
            equipment,
            self.relations
                .as_ref()
                .map_or_else(Vec::new, |r| r.positions(&state.memory)),
        )
    }

    fn complete(&self, progress: &Progress, state: &Prompt) -> bool {
        if let Some(r) = &self.relations {
            return r.satisfied(&state.memory);
        }
        matches!(self.goal, Goal::Deposit(n) if progress.deposited.len() >= n)
    }

    fn plan(&mut self, start: State, depth: usize) -> Result<Vec<String>> {
        let mut learned = std::collections::BTreeSet::new();
        let initial = self.mode;
        let modes = if initial == Mode::Iterated {
            &[Mode::WidthOne, Mode::WidthTwo][..]
        } else {
            std::slice::from_ref(&initial)
        };
        for &mode in modes {
            if let Some(route) = self.pass(start.clone(), depth, mode, &mut learned, None, None)? {
                return Ok(route);
            }
        }
        bail!("no route within {depth} moves")
    }

    fn pass(
        &mut self,
        start: State,
        depth: usize,
        mode: Mode,
        learned: &mut std::collections::BTreeSet<String>,
        mut objective: Option<&mut victory::Objective>,
        mut work: Option<&mut study::Work>,
    ) -> Result<Option<Vec<String>>> {
        let reduced = if self.mode == Mode::Iterated && mode == Mode::WidthTwo {
            for word in self.generator.prompt_words.values().flatten() {
                learned.remove(word);
            }
            learned.extend(self.generator.actions.iter().cloned());
            if let Some(g) = &self.generator.grammar {
                learned.extend(g.directions().cloned());
            }
            eprintln!("width=2 commands={}", learned.len());
            let mut reduced = learned.iter().cloned().collect::<Vec<_>>();
            reduced.sort_by_key(String::len);
            Some(reduced)
        } else {
            None
        };
        let begin = Instant::now();
        let mut novelty = HashMap::new();
        let initial = self.progress(&start);
        let mut queue = BTreeMap::from([((true, (0, 0), Reverse(1usize)), vec![0usize])]);
        let root = if matches!(mode, Mode::WidthOne | Mode::WidthTwo) {
            let world = World::read(&start.memory)?;
            let mut index = Novelty::new(mode == Mode::WidthTwo);
            index.admit(&world, &world);
            let mut key = self.context(&start, initial);
            if let Some(o) = &objective {
                key.2 = o.rules.context(&start);
            }
            novelty.insert(key, index);
            Some(world)
        } else {
            None
        };

        let mut seen = HashSet::from([key(&start, mode, &self.offsets)?]);
        let mut nodes = vec![Node {
            state: start.clone(),
            parent: None,
        }];

        let mut tried = 0;
        let mut rooms = HashSet::new();
        if objective.is_some()
            && let Some(world) = &root
        {
            rooms.insert(world.room);
        }
        let workers = self.workers.len();
        while let Some(((_, _, Reverse(level)), parents)) = queue.pop_last() {
            let frontier = parents
                .iter()
                .map(|&i| nodes[i].state.clone())
                .collect::<Vec<_>>();
            let rules = objective.as_ref().map(|o| o.rules.clone());
            let mut edges = frontier.iter().enumerate().flat_map(|(id, state)| {
                let mut actions = if let Some(known) = &reduced {
                    self.generator.with_prompt_words(state, known.clone())
                } else {
                    self.generator.commands(state)
                };
                if let Some(rules) = &rules {
                    rules.extend(&self.generator, state, &mut actions);
                }
                actions.into_iter().map(move |command| (id, command))
            });
            loop {
                let size = work
                    .as_ref()
                    .map_or(workers * 64, |w| (w.budget - tried).min(probe::BATCH));
                if size == 0 {
                    return Ok(None);
                }
                let batch: Vec<_> = edges.by_ref().take(size).collect();
                if batch.is_empty() {
                    break;
                }
                let n = batch.len();
                let chunks = self
                    .workers
                    .par_iter_mut()
                    .enumerate()
                    .map(|(id, vm)| {
                        batch[n * id / workers..n * (id + 1) / workers]
                            .iter()
                            .map(|(index, action)| {
                                play(vm, &frontier[*index], action, &self.goal, false)
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                tried += n;
                if let Some(w) = work.as_deref_mut() {
                    w.executed = tried;
                    w.turns = tried;
                    w.depth = level;
                }
                eprintln!(
                    "depth={level}/{depth} frontier={}/{} states={} total={tried} {:.0} moves/s",
                    batch[n - 1].0 + 1,
                    frontier.len(),
                    nodes.len(),
                    tried as f64 / begin.elapsed().as_secs_f64()
                );
                for (i, ((index, action), result)) in batch
                    .into_iter()
                    .zip(chunks.into_iter().flatten())
                    .enumerate()
                {
                    let mut parent = parents[index];
                    let result = result?;
                    if let Some(o) = objective.as_deref_mut() {
                        o.triage.executed = tried;
                        o.triage.turns += 1;
                        o.triage.terminal += usize::from(matches!(result, Outcome::End));
                    }
                    let progress = match &result {
                        Outcome::Next(s) => self.progress(s),
                        _ => Progress::default(),
                    };
                    if matches!(result, Outcome::Hit)
                        || matches!(&result,Outcome::Next(s) if self.complete(&progress,s))
                    {
                        if let Some(o) = objective.as_deref_mut() {
                            o.triage.stop = "goal";
                        }
                        if let Some(w) = work {
                            w.turns = tried - n + i + 1;
                        }
                        let mut path = vec![action];
                        while let Some((prev, a)) = &nodes[parent].parent {
                            path.push(a.clone());
                            parent = *prev;
                        }
                        path.reverse();
                        return Ok(Some(path));
                    }
                    if let Outcome::Next(state) = result
                        && level < depth
                    {
                        if rules
                            .as_ref()
                            .is_some_and(|r| r.loses_points(&nodes[parent].state, &state))
                        {
                            if let Some(o) = objective.as_deref_mut() {
                                o.triage.point_losses += 1;
                            }
                            continue;
                        }
                        let priority = if root.is_some() {
                            let rank = if let Some(o) = objective.as_deref_mut() {
                                o.record(&state, &nodes, parent, &action, &progress)
                            } else {
                                self.relations
                                    .as_ref()
                                    .map_or_else(|| progress.rank(), |r| r.rank(&state.memory))
                            };
                            (!progress.damaged, rank, Reverse(level + 1))
                        } else {
                            (true, (0, 0), Reverse(level + 1))
                        };
                        let fresh = match &root {
                            Some(initial) => novelty
                                .entry({
                                    let mut key = self.context(&state, progress);
                                    if let Some(rules) = &rules {
                                        key.2 = rules.context(&state);
                                    }
                                    key
                                })
                                .or_insert_with(|| Novelty::new(mode == Mode::WidthTwo))
                                .admit(initial, &World::read(&state.memory)?),
                            None => seen.insert(key(&state, mode, &self.offsets)?),
                        };
                        if fresh {
                            if let Some(o) = objective.as_deref_mut() {
                                if nodes.len() >= self.state_limit {
                                    o.triage.stop = "budget";
                                    return Ok(None);
                                }
                                o.triage.retained += 1;
                            }
                            let room = if objective.is_some() || self.generator.expedition.is_some()
                            {
                                Some(World::read(&state.memory)?.room)
                            } else {
                                None
                            };
                            if let Some(room) = room
                                && rooms.insert(room)
                            {
                                if let Some(o) = objective.as_deref_mut() {
                                    o.triage.rooms = rooms.len();
                                }
                                eprintln!(
                                    "discovered room={room} {:?} depth={level}",
                                    self.workers[0].get_object_name(room)
                                );
                            }
                            if self.mode == Mode::Iterated && mode == Mode::WidthOne {
                                learned.insert(action.clone());
                            }
                            ensure!(nodes.len() < self.state_limit, "state budget exceeded");
                            queue.entry(priority).or_default().push(nodes.len());
                            nodes.push(Node {
                                state,
                                parent: Some((parent, action)),
                            });
                        } else if let Some(o) = objective.as_deref_mut() {
                            o.triage.novelty_pruned += 1;
                        }
                    }
                }
            }
        }
        Ok(None)
    }
}

fn bootstrap(live: &mut Vm, goal: &Goal, prefix: Option<&str>, trace: bool) -> Result<Outcome> {
    if let Some(path) = prefix {
        let text = fs::read_to_string(path)?;
        let cmds = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>();
        ensure!(!cmds.is_empty(), "empty command prefix");
        let start = Instant::now();
        let neutral = Goal::Pc(usize::MAX);
        let mut current = advance(live, &neutral, false)?;
        for (index, cmd) in cmds.iter().enumerate() {
            let Outcome::Next(state) = current else {
                bail!("prefix ended before command {}", index + 1)
            };
            let last = index + 1 == cmds.len();
            current = play(
                live,
                &state,
                cmd,
                if last { goal } else { &neutral },
                last && trace,
            )?;
        }
        eprintln!(
            "prefix={0}/{0} {1:.0} moves/s",
            cmds.len(),
            cmds.len() as f64 / start.elapsed().as_secs_f64()
        );
        Ok(current)
    } else {
        advance(live, goal, trace)
    }
}

fn solve(
    story: &[u8],
    goal: Goal,
    depth: usize,
    seed: u32,
    commands: Vec<String>,
) -> Result<Vec<String>> {
    solve_measured(
        story,
        goal,
        depth,
        seed,
        commands,
        None,
        &mut graph::Work::default(),
    )
}

fn solve_measured(
    story: &[u8],
    goal: Goal,
    depth: usize,
    seed: u32,
    commands: Vec<String>,
    start: Option<State>,
    work: &mut graph::Work,
) -> Result<Vec<String>> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected a V3 story");
    let mut mode = Mode::Exact;
    let mut projection = None;
    let mut generator = None;
    let mut prompt_words = BTreeMap::new();
    let mut graph_mode = None;
    let mut compact = false;
    let mut symbolic = false;
    let mut guidance = None;
    let mut state_limit = 50_000;
    let mut facts = None;
    let mut prefix = None;
    let mut frotz = false;
    let mut trace = false;
    let mut templates = commands.as_slice();
    while let Some((flag, tail)) = templates.split_first() {
        match flag.as_str() {
            "--graph" | "--strong" => {
                ensure!(
                    graph_mode.replace(flag == "--strong").is_none(),
                    "choose one graph mode"
                );
            }
            flag if flag.starts_with("--from=") => prefix = flag.strip_prefix("--from="),
            flag if flag.starts_with("--states=") => {
                state_limit = flag["--states=".len()..].parse()?;
                ensure!(state_limit > 0, "state limit must be positive");
            }
            flag if flag.starts_with("--facts=") => facts = flag.strip_prefix("--facts="),
            "--compact" => compact = true,
            "--symbolic" | "--causal" | "--subgoals" | "--semantic" | "--temporal" => {
                use causal::Guidance::*;
                guidance = guidance.max(match flag.as_str() {
                    "--temporal" => Some(Temporal),
                    "--semantic" => Some(Semantic),
                    "--subgoals" => Some(Subgoals),
                    "--causal" => Some(Causal),
                    _ => None,
                });
                symbolic = true;
                compact = true;
            }
            flag if flag.starts_with("--prompt-words=") => {
                prompt_words = victory::prompt_words(story, &flag["--prompt-words=".len()..])?;
            }
            "--frotz" => frotz = true,
            "--deps" => trace = true,
            flag if flag.starts_with("--world=") => {
                projection = flag.strip_prefix("--world=");
                mode = Mode::World;
            }
            "--world" => mode = Mode::World,
            "--world-globals" => mode = Mode::WorldGlobals,
            "--iw" => mode = Mode::Iterated,
            "--iw1" => mode = Mode::WidthOne,
            "--iw2" => mode = Mode::WidthTwo,
            opt @ ("--explore" | "--actors" | "--zil") => {
                ensure!(
                    generator.replace(opt).is_none(),
                    "choose one action generator"
                );
            }
            _ if flag.starts_with("--") => bail!("unknown option {flag}"),
            _ => break,
        }
        templates = tail;
    }
    ensure!(
        (facts.is_none() && !compact) || graph_mode.is_some(),
        "--compact, --symbolic, --causal, --subgoals, --semantic, --temporal and --facts require --graph or --strong"
    );
    ensure!(
        graph_mode.is_none() || mode == Mode::Exact,
        "graph search cannot use novelty or world pruning"
    );
    let make = || {
        let mut vm = machine(story, seed);
        if frotz {
            frotz::configure(&mut vm, seed);
        }
        vm
    };
    let mut live = make();
    let mut expected = make();
    let interactive = start.is_none();
    let mut actual = if let Some(s) = start {
        live.resume_prompt(&s);
        Outcome::Next(s)
    } else {
        bootstrap(&mut live, &goal, prefix, true)?
    };
    let mut predicted = if prefix.is_some() {
        actual.clone()
    } else if graph_mode.is_some() {
        Outcome::End
    } else {
        advance(&mut expected, &goal, false)?
    };
    let mut dependencies = match &actual {
        Outcome::Next(p) if trace => Some(deps::Dependencies::new(&p.memory)),
        _ => None,
    };
    let mut vocabulary = Generator::from_story(story, &live, generator)?;
    let relations = if let Goal::In(spec) = &goal {
        Some(relations::Relations::parse(
            spec,
            story,
            &live,
            vocabulary.actors.is_some(),
        )?)
    } else {
        None
    };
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
    if templates.is_empty() && generator.is_none() {
        actions = dictionary;
    }
    ensure!(generator.is_some() || !actions.is_empty(), "no commands");
    let treasures = if let Goal::Deposit(n) = goal {
        let model = Treasures::parse(story, &live)?;
        ensure!(n <= model.items.len(), "too many treasures requested");
        Some(model)
    } else {
        None
    };
    let offsets = if let Some(path) = projection {
        ensure!(mode == Mode::World, "choose one pruning mode");
        oracle::refine::load(story, &fs::read(path)?)?
    } else {
        BTreeMap::new()
    };
    vocabulary.actions = actions;
    vocabulary.prompt_words = prompt_words;
    let mut search = Search {
        offsets,
        state_limit,
        causal: None,
        generator: vocabulary,
        relations,
        treasures,
        mode,
        workers: (0..rayon::current_num_threads()).map(|_| make()).collect(),
        goal,
    };
    if let (Some(mode), Outcome::Next(start)) = (guidance, &actual) {
        search.causal = causal::Plan::new(story, &live, start, &search, mode)?;
        if search.causal.is_none() {
            eprintln!("no causal model for this request, using symbolic search");
        }
    }
    let mut strategy = None;
    let mut route = Vec::new();
    let mut plan = Vec::new();
    loop {
        let state = match actual {
            Outcome::Hit => return Ok(route),
            Outcome::Next(s) => s,
            Outcome::End => bail!("live run ended before goal"),
        };
        let p = search.progress(&state);
        if let Some(t) = &search.treasures {
            let names = |ids: &[u8]| {
                ids.iter()
                    .map(|&id| live.get_object_name(id.into()))
                    .collect::<Vec<_>>()
            };
            eprintln!(
                "inventory treasures={:?} deposited={:?}",
                names(&t.carried(&state.memory)),
                names(&p.deposited)
            );
        }
        if search.complete(&p, &state) {
            return Ok(route);
        }
        let remaining = depth - route.len();
        ensure!(remaining > 0, "live move budget exhausted");
        let command = if let Some(strong) = graph_mode {
            if strategy.is_none() {
                strategy = Some(graph::build(
                    &mut search,
                    &state,
                    remaining,
                    graph::Options {
                        strong,
                        path: facts,
                        compact,
                        symbolic,
                    },
                    work,
                )?);
            }
            strategy.as_ref().unwrap().command(&state, remaining)?
        } else {
            if !matches!(&predicted, Outcome::Next(p) if p == &state) {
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
            let command = plan.pop().unwrap();

            predicted = play(&mut expected, &p, &command, &search.goal, false)?;
            command
        };
        if interactive {
            println!("> {command}");
        }
        live.resume_prompt(&state);
        if dependencies.is_some() {
            live.start_trace();
        }
        live.handle_input(command.clone());
        actual = advance(&mut live, &search.goal, interactive)?;
        route.push(command);
        if let Some(deps) = &mut dependencies {
            let (mem, events) = live.finish_trace();
            eprintln!(
                "turn={} reads_from={:?}",
                route.len(),
                deps.observe(mem, &events)
            );
        }
    }
}

fn run(args: &[String]) -> Result<Vec<String>> {
    ensure!(
        args.len() >= 3,
        "usage: invisisolver STORY GOAL DEPTH [SEED [--world[=FILE]|--world-globals|--iw|--iw1|--iw2|--graph|--strong] [--compact|--symbolic|--causal|--subgoals|--semantic|--temporal] [--states=N] [--from=FILE] [--facts=FILE] [--zil|--explore|--actors] [--prompt-words=ENDING] [--deps] [--frotz] [COMMAND ...]]"
    );
    solve(
        &fs::read(&args[0])?,
        Goal::parse(&args[1])?,
        args[2].parse()?,
        args.get(3).map_or(Ok(1), |s| s.parse())?,
        args.get(4..).unwrap_or_default().to_vec(),
    )
}

pub fn cli() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [flag, manifest, policy] = args.as_slice()
        && flag == "--evaluate-planner"
    {
        return oracle::fixtures::planner::run(manifest, policy);
    }
    if let [flag, manifest, policy] = args.as_slice()
        && flag == "--evaluate"
    {
        return study::run(manifest, policy);
    }
    if let [file, flag, rest @ ..] = args.as_slice() {
        let tool: fn(&[u8], &[String]) -> Result<()> = match flag.as_str() {
            "--debug" => debug::run,
            "--ir" => ir::run,
            "--disasm" => dis::run,
            "--probe" => probe::run,
            "--evolve" => evolve::run,
            "--bench" => probe::bench,
            "--compare" => provenance::compare,
            "--index" => index::run,
            "--slice" => provenance::slice,
            _ => return solver_cli(&args),
        };
        let story = fs::read(file)?;
        ensure!(
            story.len() >= 64 && story[0] == 3,
            "expected trusted V3 story"
        );
        return tool(&story, rest);
    }
    solver_cli(&args)
}

fn solver_cli(args: &[String]) -> Result<()> {
    if let [file, flag, rest @ ..] = args
        && flag == "--puzzles"
    {
        return puzzles::run(&fs::read(file)?, rest);
    }
    if let [file, flag, rest @ ..] = args
        && matches!(
            flag.as_str(),
            "--zork1" | "--zork2" | "--zork3" | "--suspended" | "--planetfall"
        )
    {
        return guided::run(&fs::read(file)?, &flag[2..], rest);
    }
    if let [file, flag, rest @ ..] = args
        && flag == "--budget-search"
    {
        return budget::run(&fs::read(file)?, rest);
    }
    if let [file, flag, rest @ ..] = args
        && matches!(
            flag.as_str(),
            "--goal-oracles" | "--check-goals" | "--audit-transition"
        )
    {
        return oracle::fixtures::run(&fs::read(file)?, flag, rest);
    }
    if let [file, flag, seed, output] = args
        && flag == "--relocate"
    {
        let (image, map) = oracle::relocate(&fs::read(file)?, seed.parse()?)?;
        std::io::Write::write_all(&mut fs::File::create_new(output)?, &image)?;
        println!("{map}");
        return Ok(());
    }
    if let [file, flag, rest @ ..] = args
        && flag == "--discover"
    {
        ensure!(rest.len() <= 1, "optional seed");
        println!(
            "{}",
            oracle::discover(&fs::read(file)?, rest.first().map_or(Ok(1), |s| s.parse())?)?
        );
        return Ok(());
    }
    if let [file, flag, goal, path, rest @ ..] = args
        && (flag == "--oracle"
            || flag == "--fuzz"
            || flag == "--navigate"
            || flag == "--order"
            || flag == "--learn-actions"
            || flag == "--regress"
            || flag == "--execute"
            || flag.starts_with("--select=")
            || flag.starts_with("--refine="))
    {
        ensure!(rest.len() <= 1, "expected optional seed");
        let script = fs::read_to_string(path)?;
        let seed = match rest.first() {
            Some(s) => s.parse()?,
            None if flag == "--execute" => oracle::saved_seed(&script)?,
            None => 1,
        };
        println!(
            "{}",
            oracle::report(
                &fs::read(file)?,
                goal,
                &script,
                seed,
                match flag.as_str() {
                    "--fuzz" => oracle::Mode::Fuzz,
                    "--navigate" => oracle::Mode::Navigate,
                    "--order" => oracle::Mode::Order,
                    "--learn-actions" => oracle::Mode::LearnActions,
                    "--regress" => oracle::Mode::Regress,
                    "--execute" => oracle::Mode::Execute,
                    _ if flag.starts_with("--select=") =>
                        oracle::Mode::Select(fs::read_to_string(&flag["--select=".len()..])?),
                    "--oracle" => oracle::Mode::Oracle,
                    _ => oracle::Mode::Refine(&flag["--refine=".len()..]),
                }
            )?
        );
        return Ok(());
    }
    if let [story, flag, ending, rest @ ..] = args
        && flag == "--victory"
    {
        ensure!(rest.len() <= 1, "expected optional state budget");
        println!(
            "{}",
            victory::report(
                &fs::read(story)?,
                ending,
                rest.first().map(|s| s.parse()).transpose()?
            )?
        );
        return Ok(());
    }
    if let [story, flag, commands @ ..] = args
        && flag == "--analyze"
    {
        println!("{}", analyze::report(&fs::read(story)?, commands)?);
        return Ok(());
    }
    let route = run(args)?;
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
    fn route_for_seed_across_worker_counts() {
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
    fn requested_seed_controls_planning() -> Result<()> {
        let route = solve(
            &puzzle(),
            Goal::parse("VICTORY")?,
            2,
            123456,
            vec!["start".into(), "right".into()],
        )?;
        assert_eq!(route, ["start", "right"]);
        Ok(())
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
        assert!(
            key(&root, Mode::Exact, &BTreeMap::new()).unwrap()
                != key(&next, Mode::Exact, &BTreeMap::new()).unwrap()
        );
        assert!(
            key(&root, Mode::World, &BTreeMap::new()).unwrap()
                == key(&next, Mode::World, &BTreeMap::new()).unwrap()
        );
    }

    #[test]
    fn recover_and_combine_actions() {
        let story = fs::read("target/zork1.z3").unwrap();
        let goal = Goal::parse("room=North of House").unwrap();
        let route = solve(
            &story,
            goal,
            1,
            1,
            vec!["--iw1".into(), "--zil".into(), "--deps".into()],
        )
        .unwrap();
        assert_eq!(route, ["n"]);
        let actions = [
            "--iw",
            "n",
            "e",
            "open window",
            "enter",
            "w",
            "move rug",
            "open trap",
            "d",
            "take lamp",
            "turn on lamp",
        ];
        let goal = Goal::parse("dark and damp cellar").unwrap();
        let path = solve(&story, goal, 10, 1, actions.map(String::from).into()).unwrap();
        for required in ["move rug", "open trap", "turn on lamp"] {
            assert!(path.iter().any(|command| command == required));
        }
    }

    #[test]
    fn reject_invalid_story_access_before_mutation() {
        let mut story = puzzle();
        let pc = usize::from(u16::from_be_bytes([story[6], story[7]]));
        let end = u16::from_be_bytes([story[14], story[15]]);
        let [hi, lo] = (end - 1).to_be_bytes();
        let store_word = [0xe1, 0x17, hi, lo, 0, 1];
        let store_byte = [0xe2, 0x17, hi, lo, 1, 1];
        let test_attr = [0xca, 0x1f, 0xff, 0xff, 0, 0xc2];
        let set_attr = [0xcb, 0x1f, 0, 1, 32, 0xba];
        for (instruction, message) in [
            (store_word, "store outside dynamic memory"),
            (store_byte, "store outside dynamic memory"),
            (test_attr, "invalid object attribute"),
            (set_attr, "invalid object attribute"),
        ] {
            story[pc..pc + instruction.len()].copy_from_slice(&instruction);
            let mut vm = machine(&story, 1);
            let before = vm.debug_memory().to_vec();
            let error = advance(&mut vm, &Goal::Pc(usize::MAX), false).unwrap_err();
            assert!(error.to_string().contains(message));
            assert_eq!(vm.debug_memory(), before);
        }
    }

    #[test]
    fn cached_instructions_respect_breakpoints_and_memory_traces() -> Result<()> {
        let mut story = puzzle();
        let pc = usize::from(u16::from_be_bytes([story[6], story[7]]));
        story[pc..pc + 3].copy_from_slice(&[0xb4, 0xb4, 0xba]);
        let mut vm = machine(&story, 1);
        let mut start = vm.debug_checkpoint();
        assert_eq!(vm.step()?, Step::Done);
        vm.debug_restore(&start, false);
        assert_eq!(vm.run_until(|i| i.addr == pc + 1)?, None);
        assert_eq!(vm.debug_pc(), pc + 1);
        vm.debug_restore(&start, false);
        vm.start_trace();
        assert_eq!(vm.step()?, Step::Done);
        let (_, events) = vm.finish_trace();
        for addr in pc..pc + 3 {
            assert!(events.contains(&(false, addr, 1)));
        }
        start.pc = start.memory.len() - 2;
        start.memory[start.pc..].copy_from_slice(&[0xb4, 0xba]);
        vm.debug_restore(&start, false);
        assert_eq!(vm.step()?, Step::Done);
        start.memory[start.pc] = 0xba;
        vm.debug_restore(&start, false);
        assert_eq!(vm.step()?, Step::Done);
        assert_eq!(vm.debug_pc(), start.pc);
        Ok(())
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

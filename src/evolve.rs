//! Evolution of priority permutations over assisted, room-bound operations.
use crate::{Goal, Outcome, State, Vm, advance, frotz, machine};
use anyhow::{Result, bail, ensure};
use rand::{RngExt, SeedableRng, rngs::StdRng, seq::SliceRandom};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet, VecDeque},
    fs,
    time::Instant,
};

#[derive(Deserialize)]
struct Fact(usize, u16, u16);
impl Fact {
    fn holds(&self, vm: &Vm) -> bool {
        let mem = vm.debug_memory();
        let value = if self.1 == u16::MAX {
            u16::from_be_bytes([mem[self.0], mem[self.0 + 1]])
        } else {
            mem[self.0] as u16 & self.1
        };
        value == self.2
    }
}
#[derive(Deserialize)]
struct Operation {
    room: u16,
    command: Option<String>,
    before: Vec<Fact>,
    after: Vec<Fact>,
}
#[derive(Deserialize)]
struct Task {
    story: String,
    seed: u32,
    ending: usize,
    finish: u16,
    suffix: Vec<String>,
    edges: Vec<(u16, u16, String)>,
    goals: Vec<Fact>,
    ordered: bool,
    blocks: Vec<Vec<Operation>>,
}

struct Node {
    prompt: State,
    parent: usize,
    commands: Vec<String>,
    length: usize,
    goals: usize,
    signature: Vec<bool>,
}
type Rank = (bool, usize, usize, Reverse<usize>);
type Arrival = Option<(State, Vec<String>)>;
struct Search<'a> {
    task: &'a Task,
    vm: Vm,
    edges: HashMap<u16, Vec<usize>>,
    nodes: Vec<Node>,
    cache: HashMap<(usize, usize), Option<usize>>,
    travel_cache: HashMap<(usize, u16), Arrival>,
    hits: usize,
    probes: usize,
    budget: usize,
}

impl<'a> Search<'a> {
    fn new(task: &'a Task, story: &[u8], budget: usize) -> Result<Self> {
        ensure!(
            format!("{:x}", Sha256::digest(story)) == task.story,
            "wrong story"
        );
        ensure!(
            !task.blocks.is_empty()
                && task.blocks.iter().all(|b| !b.is_empty())
                && !task.suffix.is_empty()
                && budget > 0,
            "empty search"
        );
        for fact in task.goals.iter().chain(
            task.blocks
                .iter()
                .flatten()
                .flat_map(|op| op.before.iter().chain(&op.after)),
        ) {
            ensure!(fact.0 < story.len() - 1, "invalid field");
        }
        let mut vm = machine(story, task.seed);
        frotz::configure(&mut vm, task.seed);
        let Outcome::Next(prompt) = advance(&mut vm, &Goal::Pc(task.ending), false)? else {
            bail!("no initial prompt")
        };
        let mut edges = HashMap::<u16, Vec<usize>>::new();
        for (i, (from, _, _)) in task.edges.iter().enumerate() {
            edges.entry(*from).or_default().push(i);
        }
        Ok(Self {
            vm,
            task,
            edges,
            nodes: vec![Node {
                prompt,
                parent: 0,
                commands: vec![],
                length: 0,
                goals: 0,
                signature: vec![],
            }],
            cache: HashMap::new(),
            travel_cache: HashMap::new(),
            hits: 0,
            probes: 0,
            budget,
        })
    }
    fn room(&self) -> u16 {
        let g = self.vm.globals_base();
        u16::from_be_bytes([self.vm.debug_memory()[g], self.vm.debug_memory()[g + 1]])
    }
    fn step(&mut self, commands: &mut Vec<String>, cmd: &str) -> Option<Outcome> {
        if self.probes >= self.budget {
            return None;
        }
        self.probes += 1;
        self.vm.handle_input(cmd.to_owned());
        commands.push(cmd.to_owned());
        advance(&mut self.vm, &Goal::Pc(self.task.ending), false).ok()
    }
    fn normal(&mut self, commands: &mut Vec<String>, cmd: &str) -> Option<()> {
        matches!(self.step(commands, cmd)?, Outcome::Next(_)).then_some(())
    }
    fn path(&self, target: u16, banned: &HashSet<usize>) -> Option<Vec<usize>> {
        let start = self.room();
        let mut prev = HashMap::new();
        let mut queue = VecDeque::from([start]);
        while let Some(room) = queue.pop_front() {
            if room == target {
                let mut path = vec![];
                let mut at = room;
                while at != start {
                    let edge: usize = prev[&at];
                    path.push(edge);
                    at = self.task.edges[edge].0;
                }
                return Some(path);
            }
            for &id in self.edges.get(&room).into_iter().flatten() {
                let to = self.task.edges[id].1;
                if to != start && !banned.contains(&id) && !prev.contains_key(&to) {
                    prev.insert(to, id);
                    queue.push_back(to);
                }
            }
        }
        None
    }
    fn travel(&mut self, commands: &mut Vec<String>, target: u16) -> Option<()> {
        let mut banned = HashSet::new();
        while self.room() != target {
            for edge in self.path(target, &banned)?.into_iter().rev() {
                let (_, dest, cmd) = &self.task.edges[edge];
                let save = self.vm.prompt();
                let success = self.normal(commands, cmd).is_some() && self.room() == *dest;
                if !success {
                    if self.probes == self.budget {
                        return None;
                    }
                    self.vm.resume_prompt(&save);
                    commands.pop();
                    banned.insert(edge);
                    break;
                }
            }
        }
        Some(())
    }
    fn apply(&mut self, commands: &mut Vec<String>, op: &Operation) -> Option<()> {
        self.travel(commands, op.room)?;
        if !op.before.iter().all(|f| f.holds(&self.vm)) {
            return None;
        }
        if let Some(cmd) = &op.command {
            self.normal(commands, cmd)?;
            return op.after.iter().all(|f| f.holds(&self.vm)).then_some(());
        }
        for _ in 0..16 {
            self.normal(commands, "wait")?;
            if op.after.iter().all(|f| f.holds(&self.vm)) {
                return Some(());
            }
        }
        None
    }
    fn approach(&mut self, parent: usize, room: u16) -> Option<Vec<String>> {
        if let Some(result) = self.travel_cache.get(&(parent, room)) {
            self.hits += 1;
            let (prompt, commands) = result.as_ref()?;
            self.vm.resume_prompt(prompt);
            return Some(commands.clone());
        }

        self.vm.resume_prompt(&self.nodes[parent].prompt);
        let mut commands = vec![];
        let reached = self
            .travel(&mut commands, room)
            .map(|()| (std::sync::Arc::new(self.vm.prompt()), commands.clone()));
        let ok = reached.is_some();
        self.travel_cache.insert((parent, room), reached);
        ok.then_some(commands)
    }
    fn execute(&mut self, parent: usize, id: usize) -> Option<usize> {
        let room = self
            .task
            .blocks
            .get(id)
            .map_or(self.task.finish, |b| b[0].room);
        let mut commands = self.approach(parent, room)?;
        if let Some(block) = self.task.blocks.get(id) {
            for op in block {
                self.apply(&mut commands, op)?;
            }
        } else {
            let (last, prefix) = self.task.suffix.split_last()?;
            for cmd in prefix {
                self.normal(&mut commands, cmd)?;
            }
            if !matches!(self.step(&mut commands, last)?, Outcome::Hit) {
                return None;
            }
        }
        let signature: Vec<_> = self.task.goals.iter().map(|g| g.holds(&self.vm)).collect();
        let goals = signature.iter().filter(|&&ok| ok).count();
        let length = self.nodes[parent].length + commands.len();
        let prompt = if id == self.task.blocks.len() {
            self.nodes[parent].prompt.clone()
        } else {
            std::sync::Arc::new(self.vm.prompt())
        };
        self.nodes.push(Node {
            prompt,
            parent,
            commands,
            length,
            goals,
            signature,
        });
        Some(self.nodes.len() - 1)
    }
    fn branch(&mut self, parent: usize, id: usize) -> Option<usize> {
        if let Some(&next) = self.cache.get(&(parent, id)) {
            self.hits += 1;
            return next;
        }
        let next = self.execute(parent, id);
        self.cache.insert((parent, id), next);
        next
    }
    fn evaluate(&mut self, genes: &[usize]) -> (Rank, usize, Vec<usize>) {
        let mut executed = Vec::new();
        let mut todo = genes.to_vec();
        let mut node = 0;
        while !todo.is_empty() && self.probes < self.budget {
            let mut advanced = false;
            for (i, &id) in todo.iter().enumerate() {
                if let Some(next) = self.branch(node, id) {
                    node = next;
                    executed.push(todo.remove(i));
                    advanced = true;
                    break;
                }
                if self.probes >= self.budget {
                    break;
                }
            }
            if !advanced {
                break;
            }
        }
        let mut win = false;
        if self.nodes[node].goals == self.task.goals.len()
            && let Some(end) = self.branch(node, self.task.blocks.len())
        {
            win = true;
            node = end;
        }
        let n = &self.nodes[node];
        let completed = executed.len();
        executed.extend(todo);
        (
            (
                win,
                n.goals,
                if win { 0 } else { completed },
                Reverse(n.length),
            ),
            node,
            executed,
        )
    }
    fn witness(&self, mut node: usize) -> Vec<String> {
        let mut path = vec![];
        while node != 0 {
            path.push(&self.nodes[node].commands);
            node = self.nodes[node].parent;
        }
        path.into_iter().rev().flatten().cloned().collect()
    }
}

fn breed(a: &[usize], b: &[usize], rng: &mut StdRng) -> Vec<usize> {
    let cut = rng.random_range(0..=a.len());
    let mut child = a[..cut].to_vec();
    child.extend(b.iter().filter(|g| !a[..cut].contains(g)));
    if child.len() > 1 {
        let from = rng.random_range(0..child.len());
        let to = rng.random_range(0..child.len());
        let gene = child.remove(from);
        child.insert(to, gene);
        if rng.random_bool(0.5) {
            child.remove(rng.random_range(0..child.len()));
        }
    }
    child
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let [file, policy, budget, seed] = args else {
        bail!("--evolve TASK fixed|random|genetic PROBES SEED")
    };
    ensure!(
        matches!(policy.as_str(), "fixed" | "random" | "genetic"),
        "unknown policy"
    );
    let task: Task = serde_json::from_slice(&fs::read(file)?)?;
    let mut search = Search::new(&task, story, budget.parse()?)?;
    let mut rng = StdRng::seed_from_u64(seed.parse()?);
    let initial: Vec<_> = (0..task.blocks.len()).collect();
    let mut pool: Vec<(Rank, usize, Vec<usize>)> = vec![];
    let start = Instant::now();
    let mut trials = 0usize;
    let mut first_win = None;
    let mut archive = std::collections::BTreeMap::<Vec<bool>, (Rank, Vec<usize>)>::new();
    while search.probes < search.budget && trials < search.budget {
        let mut genes = initial.clone();
        if trials > 0 || !task.ordered && policy != "fixed" {
            if policy == "genetic" && pool.len() >= 2 && !trials.is_multiple_of(4) {
                let a = rng.random_range(0..pool.len());
                let b = rng.random_range(0..archive.len());
                let donor = &archive.values().nth(b).unwrap().1;
                genes = breed(&pool[a].2, donor, &mut rng);
            } else {
                genes.shuffle(&mut rng);
            }
        }
        let (rank, node, decoded) = search.evaluate(&genes);
        if rank.0 {
            first_win.get_or_insert(search.probes);
        }
        let key = &search.nodes[node].signature;
        if archive.get(key).is_none_or(|p| rank > p.0) {
            archive.insert(key.clone(), (rank, decoded.clone()));
        }
        trials += 1;
        if !pool.iter().any(|p| p.1 == node) {
            pool.push((rank, node, decoded));
            pool.sort_by_key(|p| Reverse(p.0));
            pool.truncate(16);
        }
        if trials.is_power_of_two() {
            eprintln!(
                "{trials} plans {}/{} probes {:.1}/s best {:?}",
                search.probes,
                search.budget,
                search.probes as f64 / start.elapsed().as_secs_f64(),
                pool[0].0
            );
        }
        if policy == "fixed" {
            break;
        }
    }
    let (rank, node, _) = &pool[0];
    let completed =
        std::iter::successors(Some(*node), |i| (*i != 0).then(|| search.nodes[*i].parent)).count()
            - 1
            - usize::from(rank.0);
    let commands = search.witness(*node);
    if rank.0 {
        let mut vm = machine(story, task.seed);
        frotz::configure(&mut vm, task.seed);
        let goal = Goal::Pc(task.ending);
        ensure!(matches!(advance(&mut vm, &goal, false)?, Outcome::Next(_)));
        for (i, cmd) in commands.iter().enumerate() {
            vm.handle_input(cmd.clone());
            let outcome = advance(&mut vm, &goal, false)?;
            ensure!(
                matches!(outcome, Outcome::Hit) == (i + 1 == commands.len())
                    && !matches!(outcome, Outcome::End),
                "failed fresh replay"
            );
        }
    }
    println!(
        "{}",
        json!({
            "win":rank.0,"joint":rank.1,"completed":completed,"commands":commands,
            "trials":trials,"probes":search.probes,"hits":search.hits,"states":search.nodes.len(),
            "first_win":first_win,"signatures":archive.len()
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches() -> Result<()> {
        let story = fs::read("target/timed.z3")?;
        let mut vm = machine(&story, 1);
        frotz::configure(&mut vm, 1);
        let g = vm.globals_base();
        let goal = Goal::Text("VICTORY".into());
        advance(&mut vm, &goal, false)?;
        for cmd in ["red", "blue", "wait", "wait", "open"] {
            vm.handle_input(cmd.into());
            advance(&mut vm, &goal, false)?;
        }
        let signal = vm.prompt();
        let mut pcs = vec![];
        for cmd in ["left", "right"] {
            vm.resume_prompt(&signal);
            vm.handle_input(cmd.into());
            let mut path = vec![];
            let (out, _) = crate::observe_output(&mut vm, &goal, false, |pc| path.push(pc))?;
            assert_eq!(matches!(out, Outcome::Hit), cmd == "left");
            pcs.push(path);
        }
        let ending = pcs[0].iter().find(|p| !pcs[1].contains(p)).unwrap();
        let room = u16::from_be_bytes([vm.debug_memory()[g], vm.debug_memory()[g + 1]]);
        let task = json!({
            "story":format!("{:x}",Sha256::digest(&story)), "seed":1,"ending":ending,"finish":room,
            "suffix":["open","left"],"goals":[[g+10,65535,2]],"ordered":false,
            "edges":[[room,255,"wait"]],
            "blocks":[
                [{"room":room,"before":[[g+6,65535,1],[g+8,65535,1]],"after":[[g+10,65535,2]]}],
                [{"room":room,"command":"blue","before":[],"after":[[g+8,65535,1]]}],
                [{"room":room,"command":"red","before":[],"after":[[g+6,65535,1]]}],
                [{"room":255,"command":"blue","before":[],"after":[]}]
            ]
        });
        let spec: Task = serde_json::from_value(task.clone())?;
        let mut search = Search::new(&spec, &story, 64)?;
        let (rank, node, _) = search.evaluate(&[3, 0, 1, 2]);
        assert!(rank.0, "{rank:?} {:?} room {room}", search.witness(node));
        assert_eq!(
            search.witness(node),
            ["blue", "red", "wait", "wait", "open", "left"]
        );
        let used = search.probes;
        assert_eq!(search.evaluate(&[3, 0, 1, 2]).1, node);
        assert_eq!(search.probes, used);
        let mut short = Search::new(&spec, &story, 2)?;
        assert!(!short.evaluate(&[1, 2, 0]).0.0);
        assert_eq!(short.probes, 2);
        let file = tempfile::NamedTempFile::new_in("target")?;
        fs::write(file.path(), serde_json::to_vec(&task)?)?;
        run(
            &story,
            &[
                file.path().display().to_string(),
                "genetic".into(),
                "128".into(),
                "1".into(),
            ],
        )
    }
}

//! Reachable prompt graph and read-before-write refinement.
mod transfer;
use super::{Goal, Outcome, Search, State, Vm, advance, policy};
use anyhow::{Context, Result, bail, ensure};
use encrusted_heart::zmachine::Choices;
use rayon::prelude::*;
use serde_json::json;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter, Write},
    sync::Arc,
    time::Instant,
};
use transfer::{Counter, Job};

const HORIZON: usize = 2;
const ROOT: usize = 3;
const MAX_OUTCOMES: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    counters: Vec<Counter>,
    pub result: Outcome,
    pub reads: Vec<usize>,
    pub writes: Vec<(usize, u8)>,
    pub choices: Choices,
}

impl Run {
    pub fn object_changes(&self, before: &[u8]) -> Result<serde_json::Value> {
        if let Outcome::Next(state) = &self.result {
            return crate::delta::changes(before, &state.memory);
        }
        let mut after = before.to_vec();
        for &(addr, value) in &self.writes {
            after[addr] = value;
        }
        crate::delta::changes(before, &after)
    }
}

pub(crate) fn observe(
    vm: &mut Vm,
    from: &State,
    command: &str,
    goal: &Goal,
    strong: bool,
    export: bool,
) -> Result<Vec<Run>> {
    let mut pending = vec![Vec::new()];
    let mut runs = Vec::new();
    while let Some(prefix) = pending.pop() {
        vm.resume_prompt(from);
        vm.trace_prompt();
        vm.choices = Some(Choices {
            profile: export,
            prefix,
            ..Default::default()
        });
        vm.handle_input(command.to_owned());
        let result = advance(vm, goal, false)?;
        let mut choices = vm.choices.take().unwrap();
        let globals = vm.globals_base();
        let (mem, events) = vm.finish_trace();
        // A prefix fixes all earlier draws. Only fork the suffix first observed here.
        if strong {
            for (i, &(_, range, value)) in
                choices.draws.iter().enumerate().skip(choices.prefix.len())
            {
                ensure!(
                    runs.len() + pending.len() + usize::from(range) <= MAX_OUTCOMES,
                    "random outcome budget exceeded for {command:?}"
                );
                for alt in (1..=range).filter(|&n| n != value) {
                    let mut fork = choices.draws[..i].iter().map(|d| d.2).collect::<Vec<_>>();
                    fork.push(alt);
                    pending.push(fork);
                }
            }
        }
        let mut reads = Vec::new();
        let mut writes = Vec::new();
        let mut flags = vec![0u8; mem.len()];
        let mut accesses = vec![
            0u8;
            if choices.updates.is_empty() {
                0
            } else {
                mem.len()
            }
        ];
        for (write, at, len) in events {
            for addr in at..(at + len).min(mem.len()) {
                if !accesses.is_empty() {
                    accesses[addr] = accesses[addr].saturating_add(1);
                }
                if write {
                    if export && flags[addr] != 2 {
                        writes.push((addr, mem[addr]));
                    }
                    flags[addr] = 2;
                } else if flags[addr] == 0 {
                    reads.push(addr);
                    flags[addr] = 1;
                }
            }
        }
        if !export {
            choices.branches = Vec::new();
            choices.draws = Vec::new();
        }
        runs.push(Run {
            counters: Counter::extract(globals, &accesses, &choices.updates),
            result,
            reads,
            writes,
            choices,
        });
    }
    Ok(runs)
}

struct Projection {
    bytes: Vec<usize>,
}

impl Projection {
    fn key(&self, s: &State) -> State {
        if self.bytes.len() == s.memory.len() {
            return s.clone();
        }
        let mut key = (**s).clone();
        key.memory = self.bytes.iter().map(|&i| s.memory[i]).collect();
        Arc::new(key)
    }
}

pub struct Graph {
    projection: Projection,
    ids: HashMap<State, usize>,
    policy: Vec<Option<(usize, usize)>>,
    edges: Vec<policy::Edge>,
}

impl Graph {
    pub fn command(&self, state: &State, remaining: usize) -> Result<String> {
        let id = self
            .ids
            .get(&self.projection.key(state))
            .context("live prompt outside the graph")?;
        let (cost, edge) = self.policy[*id].context("live prompt has no winning policy")?;
        ensure!(cost <= remaining, "policy exceeds remaining budget");
        eprintln!("policy node={id} worst_case={cost}");
        Ok(self.edges[edge].command.clone())
    }
}

// Host command generation reads room, object links, flags and property lists.
fn mark_objects(mem: &[u8], live: &mut [bool]) -> Result<()> {
    let world = crate::novelty::World::read(mem)?;
    let g = usize::from(u16::from_be_bytes([mem[12], mem[13]]));
    let base = crate::entry(mem, 1);
    live[10..14].fill(true);
    live[g..g + 2].fill(true);
    live[base..base + world.objects.len()].fill(true);
    for obj in world.objects.as_chunks::<9>().0 {
        let p = usize::from(u16::from_be_bytes([obj[7], obj[8]]));
        let mut i = p + 1 + 2 * usize::from(mem[p]);
        while mem[i] != 0 {
            i += 2 + usize::from(mem[i] >> 5);
        }
        live[p..=i].fill(true);
    }
    Ok(())
}

#[derive(Default)]
pub struct Work {
    pub executed: usize,
    pub states: usize,
    pub execution_cap: Option<usize>,
}

#[derive(Debug)]
pub enum Stop {
    States,
    Executions,
    Depth(usize),
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::States => write!(f, "graph state budget exceeded"),
            Self::Executions => write!(f, "graph execution budget exceeded"),
            Self::Depth(depth) => write!(
                f,
                "no winning policy within {depth} moves for the modeled commands and outcomes"
            ),
        }
    }
}

impl std::error::Error for Stop {}

pub struct Options<'a> {
    pub strong: bool,
    pub path: Option<&'a str>,
    pub compact: bool,
    pub symbolic: bool,
}

pub fn build(
    search: &mut Search,
    start: &State,
    limit: usize,
    options: Options<'_>,
    work: &mut Work,
) -> Result<Graph> {
    let Options {
        strong,
        path,
        compact,
        symbolic,
    } = options;
    work.states = 1;
    let mut log = path.map(File::create_new).transpose()?.map(BufWriter::new);
    let export = log.is_some();
    let begin = Instant::now();
    // Host-side observations bypass the VM's read trace.
    let host = search.generator.grammar.is_some()
        || search.generator.actors.is_some()
        || search.relations.is_some()
        || search.treasures.is_some();
    let full = host && (!compact || search.treasures.is_some());
    let mut live = vec![full; start.memory.len()];
    if host && !full {
        mark_objects(&start.memory, &mut live)?;
    }

    let mut reused = 0usize;
    let mut runs = 0usize;
    let mut tracker = crate::ir::Tracker::default();
    let mut pass = 0;
    let mut depth = if search.causal.is_some() && search.treasures.is_some() {
        1
    } else {
        limit
    };
    'refine: loop {
        let mut next_depth = usize::MAX;
        pass += 1;
        let mut projection = Projection {
            bytes: live
                .iter()
                .enumerate()
                .filter_map(|(i, &v)| v.then_some(i))
                .collect(),
        };
        if let Some(out) = &mut log {
            writeln!(
                out,
                "{}",
                json!({"pass":pass,"root":ROOT,"causal":search.causal.is_some(),"subgoals":search.causal.as_ref().is_some_and(crate::causal::Plan::uses_subgoals),"strong":strong,"depth":depth,"live":projection.bytes})
            )?;
        }
        let forecasting = search
            .causal
            .as_ref()
            .is_some_and(crate::causal::Plan::forecasting);
        let mut forecasts = vec![Vec::new()];
        let mut differs = vec![false; live.len()];
        let mut ids = HashMap::from([(projection.key(start), ROOT)]);
        let mut states = vec![start.clone()];
        let mut edges = Vec::new();
        let mut first = 0;
        let mut synthetic = 0;
        let mut joined = 0;
        let mut has_goal = false;
        for level in 1..=depth {
            let end = states.len();
            if first == end {
                break;
            }
            let frontier = states[first..].to_vec();
            let mut refined = false;
            if host && !full {
                for state in &frontier {
                    mark_objects(&state.memory, &mut live)?;
                }
                if live.iter().filter(|&&x| x).count() != projection.bytes.len() {
                    continue 'refine;
                }
            }
            let layer = std::mem::take(&mut forecasts);
            let mut jobs = frontier.iter().enumerate().flat_map(|(i, s)| {
                let mut commands = search.generator.commands(s);
                if let Some(plan) = &search.causal {
                    let deferred =
                        plan.select(&search.generator, s, depth - level + 1, &mut commands);
                    if forecasting && let Some(g) = &search.generator.grammar {
                        plan.temporal_commands(&s.memory, g, &layer[i], &mut commands);
                    }
                    next_depth = next_depth.min(deferred.saturating_add(level - 1));
                }
                commands.into_iter().map(move |cmd| (i, cmd))
            });
            let workers = search.workers.len();
            let mut positions = Vec::new();
            let edge_base = edges.len();
            let mut pending = if symbolic {
                Job::group(jobs.by_ref(), &frontier)?
            } else {
                Default::default()
            };
            loop {
                let batch: Vec<_> = if symbolic {
                    let mut count = workers.min(pending.len());
                    if let Some(cap) = work.execution_cap {
                        count = count.min(cap - work.executed);
                        ensure!(pending.is_empty() || count > 0, Stop::Executions);
                    }
                    pending.drain(..count).collect()
                } else {
                    jobs.by_ref()
                        .take(if strong { workers } else { workers * 64 })
                        .enumerate()
                        .map(Job::single)
                        .collect()
                };
                if batch.is_empty() {
                    break;
                }
                let results = search
                    .workers
                    .par_iter_mut()
                    .zip(batch.par_chunks(batch.len().div_ceil(workers)))
                    .map(|(vm, chunk)| {
                        chunk
                            .iter()
                            .map(|job| {
                                let (i, cmd) = (job.first, &job.command);
                                if full && !strong && !export && !symbolic {
                                    return super::play(vm, &frontier[i], cmd, &search.goal, false)
                                        .map(|result| {
                                            vec![Run {
                                                counters: Vec::new(),
                                                result,
                                                reads: Vec::new(),
                                                writes: Vec::new(),
                                                choices: Choices::default(),
                                            }]
                                        });
                                }
                                observe(
                                    vm,
                                    &frontier[i],
                                    cmd,
                                    &search.goal,
                                    strong,
                                    export || symbolic,
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                work.executed += results
                    .iter()
                    .flatten()
                    .filter_map(|group| group.as_ref().ok())
                    .map(Vec::len)
                    .sum::<usize>();
                for (mut job, group) in batch.into_iter().zip(results.into_iter().flatten()) {
                    let paths = group?;
                    job.split(&frontier, &paths, &mut pending);
                    let cmd = &job.command;
                    for (position, offset) in job.members() {
                        if symbolic {
                            positions.push(position);
                        }
                        let source = ROOT + first + offset;
                        let state = &frontier[offset];
                        let mut outcomes = Vec::new();
                        let hit = offset != job.first;
                        let derived;
                        let paths = if hit {
                            derived = transfer::apply(&paths, state);
                            #[cfg(test)]
                            assert_eq!(
                                derived,
                                observe(
                                    &mut search.workers[0],
                                    state,
                                    cmd,
                                    &search.goal,
                                    strong,
                                    true
                                )?
                            );
                            &derived
                        } else {
                            &paths
                        };
                        for run in paths {
                            reused += usize::from(hit);
                            runs += usize::from(!hit);
                            ensure!(runs <= 1_000_000, Stop::Executions);
                            for &a in &run.reads {
                                if !live[a] {
                                    live[a] = true;
                                    refined = true;
                                }
                            }
                            let target = match &run.result {
                                Outcome::Hit => 0,
                                Outcome::End => 1,
                                Outcome::Next(s) if search.complete(&search.progress(s), s) => 0,
                                Outcome::Next(_) if level == depth => HORIZON,
                                Outcome::Next(s) => {
                                    let key = projection.key(s);
                                    if let Some(&id) = ids.get(&key) {
                                        if compact && !full {
                                            for ((flag, &a), &b) in differs
                                                .iter_mut()
                                                .zip(&s.memory)
                                                .zip(&states[id - ROOT].memory)
                                            {
                                                *flag |= a != b;
                                            }
                                        }
                                        joined += 1;
                                        id
                                    } else {
                                        ensure!(states.len() < search.state_limit, Stop::States);
                                        let id = states.len() + ROOT;
                                        ids.insert(key, id);
                                        if forecasting {
                                            let events = tracker.forecast(
                                                &search.workers[0],
                                                &run.choices,
                                                &state.memory,
                                                &s.memory,
                                                depth - level,
                                            );
                                            if let Some(out) = &mut log
                                                && !events.is_empty()
                                            {
                                                writeln!(
                                                    out,
                                                    "{}",
                                                    json!({"forecast":events,"node":id,"pass":pass})
                                                )?;
                                            }
                                            forecasts.push(events);
                                        }
                                        states.push(s.clone());
                                        work.states = work.states.max(states.len());
                                        id
                                    }
                                }
                            };
                            has_goal |= target == 0;
                            synthetic += usize::from(!run.choices.prefix.is_empty());
                            if let Some(out) = &mut log {
                                let inputs = run
                                    .reads
                                    .iter()
                                    .map(|&i| (i, state.memory[i]))
                                    .collect::<Vec<_>>();
                                writeln!(
                                    out,
                                    "{}",
                                    json!({
                                        "pass":pass,"source":source,"target":target,"command":cmd,
                                        "reused":hit,"representative":ROOT+first+job.first,
                                        "counters":run.counters.iter().map(|c|c.fact(state)).collect::<Vec<_>>(),
                                        "objects":run.object_changes(&state.memory)?,"inputs":inputs,"writes":run.writes,"branches":run.choices.branches,
                                        "random":run.choices.draws,"forced":run.choices.prefix,
                                        "calls":run.choices.calls,"updates":run.choices.updates
                                    })
                                )?;
                            }
                            outcomes.push(target);
                        }
                        outcomes.sort_unstable();
                        outcomes.dedup();
                        edges.push(policy::Edge {
                            source,
                            command: cmd.clone(),
                            outcomes,
                        });
                    }
                }
            }
            // Restore input-order tie breaking after parallel guard partitioning.
            for i in 0..positions.len() {
                while positions[i] != i {
                    let j = positions[i];
                    positions.swap(i, j);
                    edges.swap(edge_base + i, edge_base + j);
                }
            }
            if level == depth && edges.len() > edge_base {
                next_depth = next_depth.min(depth.saturating_add(1));
            }
            first = end;
            eprintln!(
                "graph pass={pass} depth={level}/{depth} inputs={} nodes={} edges={} joins={joined} synthetic={synthetic} executions={runs} reused={reused} {:.0} runs/s",
                projection.bytes.len(),
                states.len(),
                edges.len(),
                runs as f64 / begin.elapsed().as_secs_f64()
            );
            if refined {
                // Refine in place if every previous join still agrees on all live bytes.
                if !compact || differs.iter().zip(&live).any(|(&d, &l)| d && l) {
                    continue 'refine;
                }
                projection.bytes = live
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &l)| l.then_some(i))
                    .collect();
                ids.clear();
                ids.extend(
                    states
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (projection.key(s), ROOT + i)),
                );
                if let Some(out) = &mut log {
                    writeln!(
                        out,
                        "{}",
                        json!({"pass":pass,"refined_live":projection.bytes})
                    )?;
                }
            }
            if has_goal {
                let nodes = states.len() + ROOT;
                let reduction = compact.then(|| crate::quotient::reduce(nodes, &edges));
                let policy = match &reduction {
                    Some((classes, reduced)) => {
                        let count = 1 + classes.iter().max().unwrap();
                        eprintln!(
                            "compact nodes={}/{} edges={}/{}",
                            count - ROOT,
                            states.len(),
                            reduced.len(),
                            edges.len()
                        );
                        policy::solve(count, reduced)
                    }
                    None => policy::solve(nodes, &edges),
                };
                if let Some((cost, _)) = policy[ROOT]
                    && cost <= depth
                {
                    if let Some((classes, reduced)) = reduction {
                        if let Some(out) = &mut log {
                            writeln!(out, "{}", json!({"pass":pass,"classes":classes}))?;
                            for edge in &reduced {
                                writeln!(
                                    out,
                                    "{}",
                                    json!({"pass":pass,"class":edge.source,"witness":edge.command,"successors":edge.outcomes})
                                )?;
                            }
                        }
                        for id in ids.values_mut() {
                            *id = classes[*id];
                        }
                        edges = reduced;
                    }
                    if let Some(out) = &mut log {
                        for (node, choice) in policy.iter().enumerate().skip(ROOT) {
                            if let Some((cost, index)) = choice {
                                let edge = &edges[*index];
                                writeln!(
                                    out,
                                    "{}",
                                    json!({"pass":pass,"node":node,"cost":cost,"choose":edge.command,"outcomes":edge.outcomes})
                                )?;
                            }
                        }
                        out.flush()?;
                    }
                    return Ok(Graph {
                        projection,
                        ids,
                        policy,
                        edges,
                    });
                }
            }
        }
        if let Some(out) = &mut log {
            out.flush()?;
        }
        if next_depth != usize::MAX && next_depth <= limit && next_depth > depth {
            depth = next_depth;
            continue 'refine;
        }
        if search
            .causal
            .as_mut()
            .is_some_and(crate::causal::Plan::forecast_pass)
        {
            eprintln!("causal proposals exhausted, tracking callback guards");
            continue 'refine;
        }
        if depth > 1
            && search
                .causal
                .as_mut()
                .is_some_and(crate::causal::Plan::allow_detours)
        {
            eprintln!("shortest routes exhausted, enabling detours");
            depth = limit;
            continue 'refine;
        }
        if !edges.is_empty()
            && depth > 1
            && search
                .causal
                .as_mut()
                .is_some_and(crate::causal::Plan::allow_wait)
        {
            eprintln!("causal proposals exhausted, enabling timed waits");
            depth = limit;
            continue 'refine;
        }
        if search.causal.take().is_some() {
            depth = limit;
            eprintln!("causal proposals exhausted, retrying with all generated commands");
            continue 'refine;
        }
        bail!(Stop::Depth(depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve;
    use std::{collections::BTreeSet, fs};

    fn vault(seed: u32, depth: usize, flags: &[&str]) -> Result<Vec<String>> {
        solve(
            &fs::read("target/timed.z3")?,
            Goal::parse("VICTORY")?,
            depth,
            seed,
            flags.iter().map(|s| s.to_string()).collect(),
        )
    }

    #[test]
    fn counter_and_adversarial_fork() {
        assert!(vault(1, 6, &["--iw2"]).is_err());
        assert!(vault(1, 5, &["--strong"]).is_err());
        for seed in [1, 123456] {
            let compact = vault(seed, 6, &["--strong", "--compact"]).unwrap();
            assert_eq!(compact, vault(seed, 6, &["--strong"]).unwrap());
        }
        let limited = ["red", "blue", "open", "wait", "left"];
        let mut commands = vec!["--graph"];
        commands.extend(limited);
        let route = vault(1, 6, &commands).unwrap();
        assert_eq!(&route[2..], ["wait", "wait", "open", "left"]);
        commands[0] = "--strong";
        let err = vault(1, 6, &commands).unwrap_err();
        assert!(err.to_string().contains("no winning policy"));
        assert_eq!(
            vault(123456, 6, &["--strong"]).unwrap().last().unwrap(),
            "right"
        );
    }

    #[test]
    fn exported_branches_have_witnesses_and_policy() {
        let path = format!("target/test-facts-{}.jsonl", std::process::id());
        let flag = format!("--facts={path}");
        let route = vault(1, 6, &["--strong", &flag]).unwrap();
        assert_eq!(route.len(), 6);
        let text = fs::read_to_string(&path).unwrap();
        assert!(vault(1, 6, &["--strong", &flag]).is_err());
        fs::remove_file(path).unwrap();
        let rows = text
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let pass = rows.last().unwrap()["pass"].as_u64().unwrap();
        assert!(pass > 1);
        let policy = rows
            .iter()
            .filter(|r| r["choose"].is_string())
            .map(|r| (r["node"].as_u64().unwrap(), r))
            .collect::<HashMap<_, _>>();
        let mut id = ROOT as u64;
        for cost in (3..=6).rev() {
            assert_eq!(policy[&id]["cost"], cost);
            id = policy[&id]["outcomes"][0].as_u64().unwrap();
        }
        assert_eq!(policy[&id]["choose"], "open");
        let mut draws = BTreeSet::new();
        for row in rows
            .iter()
            .filter(|r| r["pass"] == pass && r["source"] == id && r["command"] == "open")
        {
            let values: Vec<_> = row["random"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d[2].as_u64().unwrap())
                .collect();
            let choice = &policy[&row["target"].as_u64().unwrap()]["choose"];
            assert_eq!(choice, if values.contains(&1) { "left" } else { "right" });
            assert!(draws.insert(values));
        }
        assert_eq!(
            draws,
            BTreeSet::from([vec![1], vec![2, 1], vec![2, 2], vec![2, 3]])
        );
    }

    #[test]
    fn compact_export_has_a_witness_for_each_choice() -> Result<()> {
        let path = format!("target/compact-{}.jsonl", std::process::id());
        let flag = format!("--facts={path}");
        vault(123456, 6, &["--symbolic", "--strong", &flag])?;
        let text = fs::read_to_string(&path)?;
        fs::remove_file(path)?;
        let rows = text
            .lines()
            .map(serde_json::from_str::<serde_json::Value>)
            .collect::<Result<Vec<_>, _>>()?;
        assert!(rows.iter().any(|r| r["classes"][ROOT] == ROOT));
        assert!(
            rows.iter()
                .any(|r| r["reused"] == true && r["source"] != r["representative"])
        );
        for r in rows.iter().filter(|r| r["choose"].is_string()) {
            assert!(rows.iter().any(|w| w["class"] == r["node"]
                && w["witness"] == r["choose"]
                && w["successors"] == r["outcomes"]));
        }
        Ok(())
    }

    #[test]
    #[ignore = "full compact graph search in release CI"]
    fn symbolic_routes() -> Result<()> {
        for (game, goal, mode, generator, route) in [
            (
                "zork1",
                "room=Kitchen",
                "--graph",
                "--explore",
                vec!["n", "e", "open window", "w"],
            ),
            (
                "suspended",
                "in=tres:Poet",
                "--strong",
                "--actors",
                vec!["poet,w", "poet,w", "poet,get tres"],
            ),
        ] {
            let story = fs::read(format!("target/{game}.z3"))?;
            let found = solve(
                &story,
                Goal::parse(goal)?,
                route.len(),
                1,
                vec![mode.into(), "--symbolic".into(), generator.into()],
            )?;
            assert_eq!(found, route);
        }
        Ok(())
    }

    #[test]
    fn generated_actions_in_both_layouts() {
        for (story, goal, generator, route) in [
            ("zork1", "room=Behind House", "--explore", ["n", "e"]),
            (
                "suspended",
                "in=Poet:Main Supply Room",
                "--actors",
                ["poet,w", "poet,w"],
            ),
        ] {
            let data = fs::read(format!("target/{story}.z3")).unwrap();
            let path = solve(
                &data,
                Goal::parse(goal).unwrap(),
                2,
                1,
                vec!["--graph".into(), "--compact".into(), generator.into()],
            )
            .unwrap();
            assert_eq!(path, route);
        }
    }
}

//! Time-bounded exploration of V3 prompts with a relaxed backward frontier.
use crate::{Goal, Outcome, State, World, advance, machine, play};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashSet, VecDeque},
    fs,
    time::{Duration, Instant},
};

#[derive(Deserialize, Clone, Copy)]
struct Field {
    address: usize,
    width: usize,
    mask: Option<u8>,
}

impl Field {
    fn read(self, m: &[u8]) -> u64 {
        let bytes = &m[self.address..self.address + self.width];
        if let Some(mask) = self.mask {
            return (bytes[0] & mask != 0) as u64;
        }
        bytes.iter().fold(0, |n, b| (n << 8) | u64::from(*b))
    }
}

#[derive(Clone, Deserialize, Debug, PartialEq, Eq, Hash)]
#[serde(untagged)]
enum Values {
    Set(Vec<u64>),
    Less { signed_lt: u16, offset: u16 },
    Greater { signed_gt: u16, offset: u16 },
}

#[derive(Clone, Deserialize, Debug, PartialEq, Eq, Hash)]
struct Test(String, Values, bool);

impl Test {
    fn accepts(&self, x: u64) -> bool {
        let yes = match &self.1 {
            Values::Set(v) => v.contains(&x),
            Values::Less { signed_lt, offset } => {
                ((x as u16).wrapping_add(*offset) as i16) < *signed_lt as i16
            }
            Values::Greater { signed_gt, offset } => {
                (x as u16).wrapping_add(*offset) as i16 > *signed_gt as i16
            }
        };
        yes == self.2
    }
    fn shifted(&self, delta: i16) -> Self {
        let mut t = self.clone();
        match &mut t.1 {
            Values::Set(v) => {
                for x in v {
                    *x = (*x as u16).wrapping_sub_signed(delta) as u64
                }
            }
            Values::Less { offset, .. } | Values::Greater { offset, .. } => {
                *offset = offset.wrapping_add_signed(delta)
            }
        }
        t
    }
}

#[derive(Deserialize, Default)]
struct Rule {
    guards: Vec<Test>,
    effects: BTreeMap<String, u64>,
    #[serde(default)]
    deltas: BTreeMap<String, i16>,
}
impl Rule {
    fn regress(&self, goal: &[Test]) -> Option<Vec<Test>> {
        let mut before = self.guards.clone();
        for t in goal {
            if let Some(value) = self.effects.get(&t.0) {
                if !t.accepts(*value) {
                    return None;
                }
            } else {
                let need = if let Some(d) = self.deltas.get(&t.0) {
                    t.shifted(*d)
                } else {
                    t.clone()
                };
                if !before.contains(&need) {
                    before.push(need)
                }
            }
        }
        Some(before)
    }
}

#[derive(Deserialize)]
struct Command {
    text: String,
    rules: Vec<usize>,
    actor: Option<u8>,
    objects: Vec<u8>,
}
#[derive(Deserialize)]
struct Model {
    story_sha256: String,
    pc: usize,
    goal: BTreeMap<String, u64>,
    fields: BTreeMap<String, Field>,
    rules: Vec<Rule>,
    commands: Vec<Command>,
}

struct Guide {
    tests: Vec<(Field, Test)>,
    guards: Vec<Vec<usize>>,
    layers: Vec<usize>,
    cubes: Vec<Vec<usize>>,
    goals: Vec<usize>,
    projection: Vec<usize>,
    subgoals: Vec<usize>,
    common: usize,
}

impl Model {
    fn compile(&self, backward: bool) -> Guide {
        let mut ids = std::collections::HashMap::new();
        let mut tests = Vec::new();
        let mut intern = |t: &Test| {
            *ids.entry(t.clone()).or_insert_with(|| {
                tests.push((self.fields[&t.0], t.clone()));
                tests.len() - 1
            })
        };
        let guards: Vec<Vec<usize>> = self
            .rules
            .iter()
            .map(|r| r.guards.iter().map(&mut intern).collect())
            .collect();
        let target: Vec<_> = self
            .goal
            .iter()
            .map(|(k, v)| Test(k.clone(), Values::Set(vec![*v]), true))
            .collect();
        let goals: Vec<usize> = target.iter().map(&mut intern).collect();
        let mut writers = BTreeMap::<&str, Vec<usize>>::new();
        for (i, r) in self.rules.iter().enumerate() {
            for k in r.effects.keys().chain(r.deltas.keys()) {
                writers.entry(k).or_default().push(i);
            }
        }
        let mut layers = vec![usize::MAX; self.rules.len()];
        let mut queue = VecDeque::from([(target, 1)]);
        let mut cubes: Vec<Vec<usize>> = Vec::new();
        if backward {
            while let Some((goal, level)) = queue.pop_front() {
                for t in &goal {
                    for &i in writers.get(t.0.as_str()).into_iter().flatten() {
                        if layers[i] != usize::MAX {
                            continue;
                        }
                        if let Some(pre) = self.rules[i].regress(&goal) {
                            layers[i] = level;
                            cubes.push(pre.iter().map(&mut intern).collect());
                            queue.push_back((pre, level + 1));
                        }
                    }
                }
            }
        }
        let mut subgoals: Vec<_> = cubes.iter().flatten().copied().collect();
        subgoals.sort_unstable();
        subgoals.dedup();
        let mut projection: Vec<_> = self
            .rules
            .iter()
            .flat_map(|r| r.deltas.keys())
            .map(|k| self.fields[k])
            .flat_map(|f| f.address..f.address + f.width)
            .collect();
        projection.sort_unstable();
        projection.dedup();
        let common = guards
            .iter()
            .flatten()
            .chain(&goals)
            .max()
            .map_or(0, |&i| i + 1);
        Guide {
            tests,
            guards,
            layers,
            cubes,
            goals,
            projection,
            subgoals,
            common,
        }
    }
}

impl Guide {
    fn evaluate(&self, m: &[u8]) -> Vec<bool> {
        self.tests
            .iter()
            .map(|(f, t)| t.accepts(f.read(m)))
            .collect()
    }
    fn rank(&self, truth: &[bool]) -> (usize, usize, usize) {
        let goals = self.goals.iter().filter(|&&i| truth[i]).count();
        let joined = self
            .cubes
            .iter()
            .filter(|c| c.iter().all(|&i| truth[i]))
            .count();
        (
            goals,
            joined,
            self.subgoals.iter().filter(|&&i| truth[i]).count(),
        )
    }
    fn schedule(&self, commands: &[Command], m: &[u8], truth: &[bool]) -> Vec<usize> {
        let mut order = Vec::new();
        let room = u16::from_be_bytes([m[12], m[13]]) as usize;
        let here = m[room + 1];
        for (id, cmd) in commands.iter().enumerate() {
            let actor = cmd.actor.unwrap_or(0);
            let local = if actor != 0 {
                crate::parent(m, actor)
            } else {
                here
            };
            if !cmd.objects.iter().all(|&o| {
                let owner = crate::parent(m, o);
                o == actor
                    || o == local
                    || owner == actor
                    || owner == local
                    || owner == 0
                    || crate::parent(m, owner) == local
            }) {
                continue;
            }
            let mut best = (true, usize::MAX);
            for &i in &cmd.rules {
                let enabled = self.guards[i].iter().all(|&g| truth[g]);
                best = best.min((!enabled, self.layers[i]));
            }
            order.push((best, id));
        }
        order.sort_unstable();
        order.into_iter().map(|(_, i)| i).collect()
    }
}

fn peak() -> Result<usize> {
    let status = fs::read_to_string("/proc/self/status")?;
    Ok(status
        .lines()
        .find_map(|s| s.strip_prefix("VmHWM:"))
        .context("VmHWM")?
        .split_whitespace()
        .next()
        .context("peak")?
        .parse()?)
}

struct Node {
    prompt: Option<State>,
    parent: Option<(usize, usize)>,
    depth: usize,
}
fn path(nodes: &[Node], mut index: usize, commands: &[Command]) -> Vec<String> {
    let mut result = Vec::new();
    while let Some((parent, cmd)) = nodes[index].parent {
        result.push(commands[cmd].text.clone());
        index = parent;
    }
    result.reverse();
    result
}

pub(crate) fn run(story: &[u8], args: &[String]) -> Result<()> {
    let [input, arm, seconds, seed] = args else {
        anyhow::bail!("expected MODEL forward|bidirectional SECONDS SEED")
    };
    let seconds = seconds.parse::<u32>()?;
    let seed = seed.parse::<u32>()?;
    ensure!(
        matches!(arm.as_str(), "forward" | "bidirectional") && seconds > 0,
        "invalid arm or duration"
    );
    let start = Instant::now();
    let deadline = start + Duration::from_secs(seconds.into());
    let model: Model = serde_json::from_slice(&fs::read(input)?)?;
    ensure!(
        format!("{:x}", Sha256::digest(story)) == model.story_sha256,
        "story mismatch"
    );
    let goal = Goal::Pc(model.pc);
    let mut vm = machine(story, seed);
    crate::frotz::configure(&mut vm, seed);
    let Outcome::Next(root) = advance(&mut vm, &goal, false)? else {
        anyhow::bail!("expected initial prompt")
    };
    let origin = World::read(&root.memory)?;
    let count = origin.objects.len() / 9;
    ensure!(
        model.commands.iter().all(|c| c
            .objects
            .iter()
            .chain(c.actor.iter())
            .all(|&o| o > 0 && o as usize <= count)
            && c.rules.iter().all(|&i| i < model.rules.len())),
        "invalid object or rule"
    );
    ensure!(
        model.fields.values().all(|f| f.width > 0
            && f.width <= 8
            && f.address.saturating_add(f.width) <= root.memory.len()),
        "invalid field"
    );
    ensure!(
        model
            .goal
            .keys()
            .chain(model.rules.iter().flat_map(|r| {
                r.effects
                    .keys()
                    .chain(r.deltas.keys())
                    .chain(r.guards.iter().map(|t| &t.0))
            }))
            .all(|k| model.fields.contains_key(k)),
        "unmapped field"
    );
    let guide = model.compile(arm == "bidirectional");
    let key = |s: &State, w: &World, truth: &[bool]| {
        let mut bytes = Vec::with_capacity(
            w.objects.len() + 2 + guide.projection.len() + guide.common.div_ceil(8),
        );
        bytes.extend_from_slice(w.objects);
        bytes.extend(
            truth[..guide.common]
                .chunks(8)
                .map(|chunk| chunk.iter().fold(0u8, |x, &b| (x << 1) | u8::from(b))),
        );
        bytes.extend_from_slice(&w.room.to_be_bytes());
        bytes.extend(guide.projection.iter().map(|&i| s.memory[i]));
        bytes
    };
    let mut seen = HashSet::from([key(&root, &origin, &guide.evaluate(&root.memory))]);
    let mut nodes = vec![Node {
        prompt: Some(root.clone()),
        depth: 0,
        parent: None,
    }];
    let mut pending = BinaryHeap::from([((0, 0, 0), false, Reverse(0), Reverse(0))]);
    let mut novel = crate::novelty::Novelty::new(false);
    novel.admit(&origin, &origin);
    let mut best = (guide.rank(&guide.evaluate(&root.memory)), 0, Reverse(0));
    let mut selected = root.clone();
    let mut probes = 0usize;
    let mut expanded = 0usize;
    let mut depth = 0usize;
    let mut hits = 0usize;
    let mut joins = 0usize;
    let mut matched = 0usize;
    let mut predicted = 0usize;
    let mut solution = None;
    let mut next_log = start;
    'search: while let Some((_, _, _, Reverse(idx))) = pending.pop() {
        let node = &mut nodes[idx];
        let state = node.prompt.take().unwrap();
        let level = node.depth + 1;
        let truth = guide.evaluate(&state.memory);
        expanded += 1;
        for id in guide.schedule(&model.commands, &state.memory, &truth) {
            let now = Instant::now();
            if now >= deadline {
                break 'search;
            }
            if now >= next_log {
                eprintln!(
                    "{arm} {}/{}s {probes} probes {:.0}/s {} retained depth {depth}",
                    start.elapsed().as_secs(),
                    seconds,
                    probes as f64 / start.elapsed().as_secs_f64(),
                    nodes.len()
                );
                next_log = now + Duration::from_secs(15);
            }
            let cmd = &model.commands[id];
            probes += 1;
            let next = match play(&mut vm, &state, &cmd.text, &goal, false)? {
                Outcome::Next(s) => s,
                Outcome::Hit => {
                    let mut trace = path(&nodes, idx, &model.commands);
                    trace.push(cmd.text.clone());
                    solution = Some(trace);
                    depth = depth.max(level);
                    break 'search;
                }
                Outcome::End => continue,
            };
            let world = World::read(&next.memory)?;
            let next_truth = guide.evaluate(&next.memory);
            if !seen.insert(key(&next, &world, &next_truth)) {
                hits += 1;
                continue;
            }
            let prediction = cmd
                .rules
                .iter()
                .copied()
                .filter(|&i| guide.guards[i].iter().all(|&g| truth[g]));
            for i in prediction {
                let r = &model.rules[i];
                if r.effects.is_empty() && r.deltas.is_empty() {
                    continue;
                }
                predicted += 1;
                if r.effects
                    .iter()
                    .all(|(k, &v)| model.fields[k].read(&next.memory) == v)
                    && r.deltas.iter().all(|(k, &d)| {
                        let f = model.fields[k];
                        (f.read(&state.memory) as u16).wrapping_add_signed(d) as u64
                            == f.read(&next.memory)
                    })
                {
                    matched += 1;
                }
            }
            let rank = guide.rank(&next_truth);
            joins = joins.max(rank.1);
            let fresh = novel.admit(&origin, &world);
            let changed = world
                .objects
                .as_chunks::<9>()
                .0
                .iter()
                .zip(origin.objects.as_chunks::<9>().0)
                .filter(|(a, b)| a[..5] != b[..5])
                .count();
            let candidate = (rank, changed, Reverse(nodes.len()));
            if candidate > best {
                best = candidate;
                selected = next.clone();
            }
            pending.push((rank, fresh, Reverse(level), Reverse(nodes.len())));
            nodes.push(Node {
                prompt: Some(next),
                depth: level,
                parent: Some((idx, id)),
            });
            depth = depth.max(level);
        }
    }
    let elapsed = start.elapsed();
    let win = solution.is_some();
    let commands = solution.unwrap_or_else(|| path(&nodes, best.2.0, &model.commands));
    let mut replay = machine(story, seed);
    crate::frotz::configure(&mut replay, seed);
    let mut outcome = advance(&mut replay, &goal, false)?;
    for action in &commands {
        let Outcome::Next(state) = outcome else {
            anyhow::bail!("premature end in replay")
        };
        outcome = play(&mut replay, &state, action, &goal, false)?;
    }
    ensure!(matches!(outcome, Outcome::Hit) == win, "replay mismatch");
    if !win {
        let Outcome::Next(last) = outcome else {
            anyhow::bail!("lost replay prompt")
        };
        ensure!(last == selected, "replayed state mismatch");
    }
    println!(
        "{}",
        json!({
            "story_sha256":model.story_sha256,
            "seed":seed,
            "arm":arm,
            "seconds":seconds,
            "win":win,
            "commands":commands,
            "probes":probes,
            "expanded":expanded,
            "retained":nodes.len(),
            "elapsed_ms":elapsed.as_millis(),
            "peak_kib":peak()?,
            "depth":depth,
            "duplicates":hits,
            "backward":guide.cubes.len(),
            "max_joins":joins,
            "predicted":predicted,
            "matched":matched,
            "remaining":pending.len(),
            "max_goals":best.0.0,
            "goal_count":model.goal.len()
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_regression() {
        let rule = Rule {
            guards: vec![Test("switch".into(), Values::Set(vec![0]), false)],
            effects: BTreeMap::from([("done".into(), 1)]),
            deltas: BTreeMap::from([("ticks".into(), 1)]),
        };
        let target = Test("done".into(), Values::Set(vec![1]), true);
        let ticks = Test("ticks".into(), Values::Set(vec![0]), true);
        let pre = rule.regress(&[target, ticks]).unwrap();
        assert_eq!(pre.len(), 2);
        assert!(!pre[0].accepts(0));
        assert!(pre[1].accepts(65535));
        assert!(!pre[1].accepts(0));
        assert!(
            rule.regress(&[Test("done".into(), Values::Set(vec![1]), false)])
                .is_none()
        );
        for values in [
            Values::Less {
                signed_lt: 0,
                offset: 1,
            },
            Values::Greater {
                signed_gt: 0xffff,
                offset: 0,
            },
        ] {
            let t = Test("ticks".into(), values, true);
            let previous = t.shifted(-3);
            for x in 0..=u16::MAX {
                assert_eq!(
                    previous.accepts(x as u64),
                    t.accepts(x.wrapping_sub(3) as u64)
                );
            }
        }
    }

    #[test]
    fn counter_frontier() -> Result<()> {
        let story = fs::read("target/counter.z3")?;
        let mut vm = machine(&story, 1);
        let base = vm.globals_base() + 6;
        let mut pc = None;
        for _ in 0..8 {
            vm.step()?;
            vm.handle_input("tick".into());
        }
        vm.run_until(|i| {
            if i.text.as_deref().is_some_and(|t| t.contains("Expired")) {
                pc = Some(i.addr);
            }
            pc.is_some()
        })?;
        let mut data = json!({
          "story_sha256":format!("{:x}",Sha256::digest(&story)),
          "pc":pc.context("missing counter output")?,
          "goal":{"ticks":7},
          "fields":{"ticks":{"address":base,"width":2}},
          "rules":[{"guards":[["ticks",[7],false]],"effects":{},"deltas":{"ticks":1}}],
          "commands":[{"text":"tick","rules":[0],"objects":[]}]
        });
        let model: Model = serde_json::from_value(data.clone())?;
        let guide = model.compile(true);
        let mut memory = story.clone();
        for n in 0..=7 {
            memory[base + 1] = n;
            let rank = guide.rank(&guide.evaluate(&memory));
            assert_eq!((rank.0, rank.1), ((n == 7) as usize, (n == 6) as usize));
        }
        let file = tempfile::NamedTempFile::new_in("target")?;
        for arm in ["bidirectional", "forward"] {
            fs::write(file.path(), serde_json::to_vec(&data)?)?;
            run(
                &story,
                &[
                    file.path().display().to_string(),
                    arm.into(),
                    "2".into(),
                    "1".into(),
                ],
            )?;
            data["pc"] = json!(0);
        }
        Ok(())
    }
}

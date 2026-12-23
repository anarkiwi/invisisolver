//! Factor exploration by addressed actor and reachable object state.
use super::{Model, Rule, refine};
use crate::oracle::ordering::object_effects;
use crate::{
    Goal, Outcome, State, Vm,
    actors::Actors,
    advance, entry,
    grammar::properties,
    parent, play, syntax,
    victory::{Routine, literal},
};
use anyhow::{Context, Result, ensure};
use encrusted_heart::instruction::{Opcode, Operand};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    time::Instant,
};

const HANDLER: u8 = 11;
const LOCALS: u8 = 14;

fn prop(story: &[u8], id: u8, key: u8) -> Option<&[u8]> {
    properties(story, entry(story, id))
        .find(|(n, _)| *n == key)
        .map(|(_, d)| d)
}

struct Vocabulary {
    actors: Actors,
    actions: BTreeMap<u8, BTreeSet<u8>>,
    forms: BTreeMap<u8, BTreeSet<String>>,
    action_var: u8,
}

impl Vocabulary {
    fn parse(story: &[u8], vm: &Vm) -> Result<Self> {
        let actors = Actors::parse(story, vm)?;
        let tables = syntax::parse(story, vm.entries())?;
        let mut equal = BTreeMap::<u8, BTreeMap<u8, BTreeSet<u8>>>::new();
        for object in 1..actors.nouns.len() as u8 {
            if let Some(&[a, b]) = prop(story, object, HANDLER) {
                let addr = 2 * usize::from(u16::from_be_bytes([a, b]));
                if addr == 0 {
                    continue;
                }
                ensure!(
                    addr < story.len() && story[addr] <= 15,
                    "unsupported object handler"
                );
                for op in Routine::decode(vm, story, addr, &mut vec![]).code.values() {
                    if let (Opcode::OP2_1, [Operand::Variable(v @ 16..), args @ ..]) =
                        (op.opcode, op.operands.as_slice())
                    {
                        for x in args
                            .iter()
                            .filter_map(literal)
                            .filter(|&n| usize::from(n) < tables.actions.len())
                        {
                            equal
                                .entry(*v)
                                .or_default()
                                .entry(object)
                                .or_default()
                                .insert(x as u8);
                        }
                    }
                }
            }
        }
        let (action_var, actions) = equal
            .into_iter()
            .max_by_key(|(_, obs)| obs.len())
            .context("missing action comparisons")?;
        let mut forms = BTreeMap::<u8, BTreeSet<String>>::new();
        for &(verb, row) in &tables.rows {
            if row[0] > 0
                && let Some(template) = tables.template(verb, &row)
            {
                forms.entry(row[7]).or_default().insert(template);
            }
        }
        Ok(Self {
            actors,
            actions,
            forms,
            action_var,
        })
    }

    fn scope(&self, s: &State, actor: u8) -> Vec<u8> {
        let m = &s.memory;
        let room = parent(m, actor);
        let locals = prop(m, room, LOCALS).unwrap_or_default();
        (1..self.actors.nouns.len() as u8)
            .filter(|&o| {
                if o == actor || self.actors.nouns[o as usize].is_empty() {
                    return false;
                }
                if locals.contains(&o)
                    || o == room
                        && !self
                            .actors
                            .directions
                            .keys()
                            .any(|&k| prop(m, o, k).is_some())
                {
                    return true;
                }
                let mut p = parent(m, o);
                for _ in 0..self.actors.nouns.len() {
                    if p == room || p == actor {
                        return true;
                    }
                    if p == 0 || self.actors.actors.iter().any(|&(id, _)| p == id) {
                        return false;
                    }
                    p = parent(m, p);
                }
                false
            })
            .collect()
    }

    fn commands(&self, s: &State, actor: u8, scope: &[u8], transit: bool) -> BTreeSet<String> {
        let m = &s.memory;
        let room = parent(m, actor);
        let mut cmds: BTreeSet<_> = properties(m, entry(m, room))
            .filter_map(|(p, _)| self.actors.directions.get(&p).cloned())
            .collect();
        let noun = |id: u8| {
            let names = &self.actors.nouns[id as usize];
            names
                .iter()
                .find(|n| {
                    !scope
                        .iter()
                        .any(|&o| o != id && self.actors.nouns[o as usize].contains(n))
                })
                .unwrap_or(&names[0])
        };
        for &o in scope {
            let name = noun(o);
            if !transit {
                for verb in ["get", "get in", "get out", "exit", "open", "push"] {
                    cmds.insert(format!("{verb} {name}"));
                }
            }
            for form in self
                .actions
                .get(&o)
                .into_iter()
                .flatten()
                .filter_map(|k| self.forms.get(k))
                .flatten()
            {
                if !form.contains("<indirect>") {
                    if !transit {
                        cmds.insert(form.replace("<direct>", name));
                    }
                } else {
                    for &other in scope {
                        if other == o || parent(m, other) != actor {
                            continue;
                        }
                        for (a, b) in [(name, noun(other)), (noun(other), name)] {
                            cmds.insert(form.replace("<direct>", a).replace("<indirect>", b));
                        }
                    }
                }
            }
        }
        cmds
    }
}

struct Node {
    state: State,
    via: Option<usize>,
    transit: bool,
}

fn explore(
    story: &[u8],
    seed: u32,
    vocab: &Vocabulary,
    actor: u8,
    name: &str,
) -> Result<(Vec<Rule>, usize)> {
    let start = Instant::now();
    let mut vm = crate::machine(story, seed);
    crate::frotz::configure(&mut vm, seed);
    let goal = Goal::Pc(usize::MAX);
    let Outcome::Next(initial) = advance(&mut vm, &goal, false)? else {
        anyhow::bail!("missing prompt")
    };
    let mut rooms = HashSet::from([parent(&initial.memory, actor)]);
    let mut cargo = HashSet::new();
    let mut local = HashSet::new();
    let mut queue = VecDeque::from([Node {
        state: initial,
        via: None,
        transit: false,
    }]);
    let mut rules = vec![];
    let mut probes = 0usize;
    while let Some(Node {
        state,
        via,
        transit,
    }) = queue.pop_front()
    {
        let room = parent(&state.memory, actor);
        let scope = vocab.scope(&state, actor);
        let mut tracked = scope.clone();
        tracked.push(actor);
        tracked.sort_unstable();
        let Outcome::Next(control) = play(&mut vm, &state, "look", &goal, false)? else {
            continue;
        };
        for body in vocab.commands(&state, actor, &scope, transit) {
            let cmd = format!("{name},{body}");
            probes += 1;
            if probes.is_power_of_two() {
                eprintln!(
                    "{name}: {} rooms {} queued {probes} probes {:.1}/s",
                    rooms.len(),
                    queue.len(),
                    probes as f64 / start.elapsed().as_secs_f64()
                );
            }
            let Outcome::Next(next) = play(&mut vm, &state, &cmd, &goal, false)? else {
                continue;
            };
            let dest = parent(&next.memory, actor);
            if dest == 0 {
                continue;
            }
            let changes = object_effects(&state, &next, &control, tracked.iter().copied());
            if changes.is_empty() {
                continue;
            }
            let mut expand = rooms.insert(dest);
            let mut transport = false;
            if dest != room {
                for &o in &scope {
                    if parent(&next.memory, o) == actor && cargo.insert((dest, o)) {
                        transport = true;
                    }
                }
            } else {
                for e in &changes {
                    if e.field == 4 && e.after == actor {
                        transport |= cargo.insert((dest, e.object));
                    } else if e.object != actor && local.insert((dest, e.object, e.field, e.after))
                    {
                        expand = true;
                    }
                }
            }
            if !expand && !transport {
                continue;
            }
            let id = rules.len();
            rules.push(Rule {
                id,
                cmd,
                locations: vec![(actor, room)],
                changes,
                outcomes: vec![],
                requires: via.into_iter().collect(),
                goal: false,
                duration: 1,
                arrival: None,
            });
            queue.push_back(Node {
                state: next,
                via: Some(id),
                transit: !expand,
            });
        }
    }
    eprintln!(
        "{name}: {} rooms {} operators {probes} probes",
        rooms.len(),
        rules.len()
    );
    Ok((rules, probes))
}

pub(crate) fn discover(story: &[u8], seed: u32) -> Result<Value> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected V3");
    let vm = crate::machine(story, seed);
    let vocab = Vocabulary::parse(story, &vm)?;
    let parts = vocab
        .actors
        .actors
        .par_iter()
        .map(|(id, n)| explore(story, seed, &vocab, *id, n))
        .collect::<Result<Vec<_>>>()?;
    let mut rules = vec![];
    let mut total = 0;
    for (mut part, n) in parts {
        total += n;
        for r in &mut part {
            r.id += rules.len();
            for p in &mut r.requires {
                *p += rules.len();
            }
        }
        rules.append(&mut part);
    }
    let mut out = serde_json::to_value(Model {
        story: refine::identity(story),
        seed,
        goal: String::new(),
        rules,
    })?;
    out["discovery"] =
        json!({"probes":total,"action_variable":vocab.action_var,"handlers":vocab.actions.len()});
    Ok(out)
}

pub(crate) fn relocate(story: &[u8], seed: u64) -> Result<(Vec<u8>, Value)> {
    use rand::{SeedableRng, rngs::StdRng, seq::SliceRandom};
    ensure!(
        story.len() >= 64 && story[0] == 3 && story.len().is_multiple_of(2),
        "expected aligned V3"
    );
    let vm = crate::machine(story, 1);
    let actors = Actors::parse(story, &vm)?;
    let mut refs = BTreeMap::<usize, Vec<usize>>::new();
    for id in 1..actors.nouns.len() as u8 {
        if let Some(bytes @ &[a, b]) = prop(story, id, HANDLER) {
            let base = 2 * usize::from(u16::from_be_bytes([a, b]));
            if base != 0 {
                refs.entry(base)
                    .or_default()
                    .push(bytes.as_ptr() as usize - story.as_ptr() as usize);
            }
        }
    }
    let mut blocks: Vec<_> = refs.into_iter().collect();
    ensure!(blocks.len() > 1, "missing handlers");
    blocks.shuffle(&mut StdRng::seed_from_u64(seed));
    let mut image = story.to_vec();
    let mut map = vec![];
    for (base, slots) in blocks {
        ensure!(base < story.len() && story[base] <= 15, "bad routine");
        let routine = Routine::decode(&vm, story, base, &mut vec![]);
        ensure!(
            routine.code.keys().all(|&pc| pc >= base),
            "external backward branch"
        );
        let end = routine
            .code
            .values()
            .map(|i| i.next)
            .max()
            .context("empty handler")?;
        let start = image.len();
        image.extend_from_slice(&story[base..end]);
        if !image.len().is_multiple_of(2) {
            image.push(0);
        }
        let packed = u16::try_from(start / 2)?.to_be_bytes();
        for &at in &slots {
            image[at..at + 2].copy_from_slice(&packed);
        }
        map.push(json!({"from":base,"to":start,"bytes":end-base,"slots":slots}));
    }
    let length = u16::try_from(image.len() / 2)?;
    image[26..28].copy_from_slice(&length.to_be_bytes());
    let checksum = image[64..]
        .iter()
        .fold(0u16, |s, &b| s.wrapping_add(b.into()));
    image[28..30].copy_from_slice(&checksum.to_be_bytes());
    Ok((image, json!({"seed":seed,"handlers":map})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{Mode, report};

    fn baseline() -> &'static Value {
        static MODEL: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        MODEL.get_or_init(|| discover(&std::fs::read("target/suspended.z3").unwrap(), 1).unwrap())
    }

    fn xfail(goal: &str, reason: &str) -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        match report(&story, goal, &baseline().to_string(), 1, Mode::Regress) {
            Ok(plan) => anyhow::bail!("XPASS {goal}, promote to replay test: {}", plan["commands"]),
            Err(err) if err.to_string() == reason => Ok(()),
            Err(err) => Err(err),
        }
    }

    fn missing_acquisition(spec: &str) -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let vm = crate::machine(&story, 1);
        let rel = crate::relations::Relations::parse(spec, &story, &vm, true)?;
        let (object, actor) = rel.targets[0];
        xfail(
            &format!("in={spec}"),
            &format!("no producer of parent({object})={actor}"),
        )
    }

    #[test]
    fn xfail_autonomous_victory() -> Result<()> {
        xfail("You successfully completed your task", "untrained goal")
    }

    #[test]
    fn xfail_fuse_acquisition() -> Result<()> {
        missing_acquisition("FUSE:Iris")
    }

    #[test]
    fn xfail_cutter_acquisition() -> Result<()> {
        missing_acquisition("cutter:Sensa")
    }

    #[test]
    #[ignore = "full binary exploration"]
    fn layout_invariance() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let original = baseline();
        let (image, map) = relocate(&story, 42)?;
        assert_eq!(relocate(&story, 42)?.0, image);
        assert_ne!(relocate(&story, 43)?.0, image);
        assert_eq!(
            image.len(),
            2 * usize::from(u16::from_be_bytes([image[26], image[27]]))
        );
        for block in map["handlers"].as_array().unwrap() {
            let start = block["to"].as_u64().unwrap() as usize;
            assert!(start >= story.len());
            for at in block["slots"].as_array().unwrap() {
                let i = at.as_u64().unwrap() as usize;
                assert_eq!(
                    start,
                    2 * usize::from(u16::from_be_bytes([image[i], image[i + 1]]))
                );
            }
        }
        assert!(discover(&std::fs::read("target/zork1.z3")?, 1).is_err());
        let mut learned = discover(&image, 1)?;
        assert_eq!(learned["rules"], original["rules"]);
        learned["rules"].as_array_mut().unwrap().reverse();
        let solve = |goal| report(&image, goal, &learned.to_string(), 1, Mode::Regress);
        assert_eq!(
            solve("in=Poet:Weather Monitors;Iris:Main Supply Room")?["commands"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let result = solve("in=camera:Poet")?;
        let mut vm = crate::machine(&image, 1);
        crate::frotz::configure(&mut vm, 1);
        let mut moved = false;
        let mut prompt = |vm: &mut Vm| {
            assert!(
                vm.run_until(|i| {
                    moved |= i.addr >= story.len();
                    false
                })
                .unwrap()
                    == Some(crate::Step::ReadLine)
            );
        };
        prompt(&mut vm);
        for cmd in result["commands"].as_array().unwrap() {
            vm.handle_input(cmd.as_str().unwrap().to_owned());
            prompt(&mut vm);
        }
        assert!(moved);
        Ok(())
    }
}

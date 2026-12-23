//! Backward slice from an inline ZIL ending through conditional room exits.
use crate::{
    Generator, Goal, Mode, Node, Outcome, Progress, Search, State, advance, entry,
    grammar::Grammar, grammar::properties, machine, novelty::World, play, syntax,
    treasure::Treasures,
};
use anyhow::{Context, Result, ensure};
use encrusted_heart::instruction::{Instruction, Opcode::*, Operand::*};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) use crate::dis::{Routine, literal};

fn describe(i: &Instruction, required: bool) -> Value {
    json!({"pc":i.addr,"instruction":i.to_string(),"required":required})
}

fn global(story: &[u8], var: u8) -> usize {
    usize::from(u16::from_be_bytes([story[12], story[13]])) + 2 * usize::from(var - 16)
}

pub fn report(story: &[u8], ending: &str, budget: Option<usize>) -> Result<Value> {
    let (mut analysis, rules) = analyze(story, ending)?;
    let search = budget
        .map(|limit| attempt(story, ending, limit, rules))
        .transpose()?;
    analysis["search"] = search.unwrap_or(Value::Null);
    Ok(analysis)
}

fn analyze(story: &[u8], ending: &str) -> Result<(Value, Rules)> {
    ensure!(!ending.is_empty(), "missing ending text");
    ensure!(
        story.get(2..4) == Some(&[0, 119]) && story.get(18..24) == Some(b"880429"),
        "requires Zork I release 119"
    );
    let mut vm = machine(story, 1);
    let dictionary = vm.entries().clone();
    let tables = syntax::parse(story, &dictionary)?;
    let count = World::read(story)?.objects.len() / 9;
    let mut handlers = BTreeMap::new();
    let mut exits = Vec::new();
    let mut pending = tables.actions.clone();
    pending.extend(tables.before.iter().copied().filter(|&a| a != 0));
    for id in 1..=count as u8 {
        for (p, data) in properties(story, entry(story, id)) {
            if let (17, [a, b]) = (p, data) {
                let r = 2 * usize::from(u16::from_be_bytes([*a, *b]));
                handlers.insert(id, r);
                pending.push(r);
            }
            if let Some(names) = tables.directions.get(&p)
                && let [to, var, _, _] = *data
                && var >= 16
            {
                exits.push((id, to, var, names[0].to_string()));
            }
        }
    }
    let mut routines = BTreeMap::new();
    while let Some(base) = pending.pop() {
        routines
            .entry(base)
            .or_insert_with(|| Routine::decode(&vm, story, base, &mut pending));
    }
    eprintln!(
        "decoded {} routines, {} object handlers",
        routines.len(),
        handlers.len()
    );
    let mut ends = Vec::new();
    for (&id, base) in &handlers {
        let r = &routines[base];
        for i in r.code.values() {
            if i.text.as_ref().is_some_and(|s| s.contains(ending)) {
                ends.push((
                    id,
                    i.addr,
                    r.guards(i.addr)
                        .into_iter()
                        .map(|(i, b)| describe(i, b))
                        .collect::<Vec<_>>(),
                ));
            }
        }
    }
    ensure!(
        ends.len() == 1,
        "expected one ending in an object handler, found {}",
        ends.len()
    );
    let (room, pc, guards) = ends.pop().unwrap();
    let gates = exits.iter().map(|e| e.2).collect::<BTreeSet<_>>();
    exits.retain(|&(_, to, _, _)| to == room);
    let &(from, _, flag, _) = exits.first().context("no conditional entrance")?;
    ensure!(
        exits
            .iter()
            .all(|&(src, _, var, _)| src == from && var == flag),
        "alternative entrance conditions"
    );
    let mut writes = Vec::new();
    for (&base, r) in &routines {
        for i in r.code.values() {
            if let (OP2_13, [Small(v), value]) = (i.opcode, i.operands.as_slice())
                && *v == flag
                && literal(value).is_some_and(|n| n != 0)
            {
                writes.push((base, i.addr, r.guards(i.addr)));
            }
        }
    }
    ensure!(
        writes.len() == 1,
        "expected one literal flag producer, found {}",
        writes.len()
    );
    let (base, store, tests) = writes.pop().unwrap();
    let threshold = tests
        .iter()
        .find_map(|(i, b)| match (i.opcode, i.operands.as_slice()) {
            (OP2_1, [Variable(17), n]) if *b => literal(n),
            _ => None,
        })
        .context("missing score equality")?;
    let dirs: Vec<_> = tables
        .directions
        .values()
        .map(|v| v[0].to_owned())
        .collect();
    let names = [
        vm.get_object_name(u16::from(room)),
        vm.get_object_name(u16::from(from)),
    ];
    let goal = Goal::Text(ending.into());
    let Outcome::Next(start) = advance(&mut vm, &goal, false)? else {
        anyhow::bail!("no prompt")
    };
    ensure!(
        World::read(&start.memory)?.room == u16::from(from),
        "entrance not at start"
    );
    let mut open = start.clone();
    let addr = global(story, flag);
    ensure!(
        start.memory[addr..addr + 2] == [0, 0],
        "entrance initially enabled"
    );
    Arc::make_mut(&mut open).memory[addr..addr + 2].copy_from_slice(&1u16.to_be_bytes());
    let mut suffixes = Vec::new();
    for (_, _, _, cmd) in exits {
        ensure!(
            !matches!(play(&mut vm,&start,&cmd,&goal,false)?,Outcome::Next(s) if World::read(&s.memory)?.room==u16::from(room)),
            "ungated entrance"
        );
        if let Outcome::Next(state) = play(&mut vm, &open, &cmd, &goal, false)?
            && World::read(&state.memory)?.room == u16::from(room)
        {
            for d in &dirs {
                if matches!(play(&mut vm, &state, d, &goal, false)?, Outcome::Hit) {
                    suffixes.push([cmd.clone(), d.clone()]);
                }
            }
        }
    }
    ensure!(!suffixes.is_empty(), "ending not reached with flag set");
    let sources = crate::score::sources(story, &vm)?;
    ensure!(
        sources["total"] == threshold,
        "score budget differs from victory guard"
    );
    let base_score = routines[&base]
        .code
        .values()
        .find_map(|i| match (i.opcode, i.operands.as_slice()) {
            (OP2_20, [Variable(v @ 18..), Variable(1)]) if i.store == Some(*v) => {
                Some(global(story, *v))
            }
            _ => None,
        })
        .context("missing cumulative base score")?;
    let mut rules = Rules {
        base_score,
        ending_room: room.into(),
        ending_commands: suffixes.iter().map(|s| s[1].clone()).collect(),
        ..Rules::default()
    };
    for &var in &gates {
        let addr = global(story, var);
        rules.track.extend(addr..addr + 2);
    }
    let words = dictionary
        .iter()
        .map(|(word, &addr)| (addr, word.as_str()))
        .collect();
    let effects = rules.regress(story, &routines, &handlers, &tables, &gates, &words)?;
    Ok((
        json!({"prompt_words":rules.prompt_words,"sources":sources,"producers":effects,"ending":{"text":ending,"pc":pc,"room":names[0],"guards":guards},"entrance":{"from":names[1],"global":flag-16,"conditional_suffixes":suffixes},"producer":{"routine":base,"pc":store,"guards":tests.iter().map(|(i,b)|describe(i,*b)).collect::<Vec<_>>()},"score":threshold}),
        rules,
    ))
}

pub(super) type PromptWords = BTreeMap<usize, BTreeSet<String>>;

pub(super) fn prompt_words(story: &[u8], ending: &str) -> Result<PromptWords> {
    Ok(analyze(story, ending)?.1.prompt_words)
}

// V3 parse buffers store the first dictionary address at word index one.
fn input_prompt(r: &Routine, test: &Instruction, local: u8) -> Option<usize> {
    let mut path = r.ancestors(test.addr);
    let (load, _) = path.find(|(i, _)| {
        i.store == Some(local)
            || matches!((i.opcode, i.operands.as_slice()), (OP2_13, [Small(v), _]) if *v == local)
            || i.opcode == VAR_228
    })?;
    let (OP2_15, [Variable(buffer), index]) = (load.opcode, load.operands.as_slice()) else {
        return None;
    };
    let (read, _) = path.find(|(i, _)| i.opcode == VAR_228)?;
    (literal(index) == Some(1)
        && matches!(read.operands.as_slice(), [_, Variable(parse)] if parse == buffer))
    .then_some(read.addr)
}

pub type Bindings = BTreeMap<u8, BTreeSet<(u8, BTreeSet<u8>)>>;
#[derive(Default)]
pub struct Rules {
    prompt_words: PromptWords,
    base_score: usize,
    ending_room: u16,
    ending_commands: BTreeSet<String>,
    local: BTreeMap<u16, BTreeSet<String>>,
    actions: Bindings,
    track: BTreeSet<usize>,
}
impl Rules {
    fn regress(
        &mut self,
        story: &[u8],
        routines: &BTreeMap<usize, Routine>,
        handlers: &BTreeMap<u8, usize>,
        tables: &syntax::Tables<'_>,
        gates: &BTreeSet<u8>,
        words: &BTreeMap<usize, &str>,
    ) -> Result<Vec<Value>> {
        const ACTION: u8 = 102;
        const DIRECT: u8 = 88;
        const INDIRECT: u8 = 158;
        let mut effects = Vec::new();
        let mut targets = BTreeSet::new();
        for id in 1..=(World::read(story)?.objects.len() / 9) as u8 {
            if let Some(bytes) = crate::score::prop(story, id, 13)
                && bytes.iter().any(|&b| b != 0)
            {
                if crate::score::prop(story, id, 12).is_some() {
                    targets.insert(id);
                }
                let offset = bytes.as_ptr() as usize - story.as_ptr() as usize;
                self.track.extend(offset..offset + bytes.len());
            }
        }
        let bonus = global(story, 16 + crate::score::SHAFT_BONUS);
        self.track.extend(bonus..bonus + 2);
        for (&routine, r) in routines {
            let actors = handlers
                .iter()
                .filter_map(|(&obj, &addr)| (addr == routine).then_some(obj))
                .collect::<Vec<_>>();
            for i in r.code.values() {
                let (object, gate) = match (i.opcode, i.operands.as_slice()) {
                    (OP2_13, [Small(v), val])
                        if gates.contains(v) && literal(val).is_some_and(|n| n != 0) =>
                    {
                        (None, Some(*v - 16))
                    }
                    (OP2_12 | OP2_14, [obj, _])
                        if let Some(id) = literal(obj)
                            .and_then(|x| u8::try_from(x).ok())
                            .filter(|v| targets.contains(v)) =>
                    {
                        (Some(id), None)
                    }
                    _ => continue,
                };
                let tests = r.guards(i.addr);
                for (test, required) in &tests {
                    if *required
                        && let (OP2_1, [Variable(local @ 1..=15), args @ ..]) =
                            (test.opcode, test.operands.as_slice())
                        && let Some(pc) = input_prompt(r, test, *local)
                    {
                        for addr in args.iter().filter_map(literal) {
                            if let Some(&word) = words.get(&usize::from(addr)) {
                                self.prompt_words
                                    .entry(pc)
                                    .or_default()
                                    .insert(word.to_owned());
                            }
                        }
                    }
                }
                let eq = |var: u8| {
                    tests
                        .iter()
                        .filter_map(move |(test, b)| {
                            match (test.opcode, test.operands.as_slice()) {
                                (OP2_1, [Variable(v), args @ ..]) if *b && *v == var => Some(args),
                                _ => None,
                            }
                        })
                        .flatten()
                        .filter_map(literal)
                        .filter_map(|v| u8::try_from(v).ok())
                        .collect::<BTreeSet<_>>()
                };
                let actions = eq(ACTION);
                let direct = eq(DIRECT);
                let indirect = eq(INDIRECT);
                for (test, _) in &tests {
                    if matches!(test.opcode, OP2_4 | OP2_5)
                        && let Small(var @ 16..) = test.operands[0]
                    {
                        let addr = global(story, var);
                        self.track.extend(addr..addr + 2);
                    }
                }
                for obj in if direct.is_empty() {
                    actors.clone()
                } else {
                    direct.iter().copied().collect()
                } {
                    for &action in &actions {
                        if gate.is_some() && !indirect.is_empty() {
                            self.track.insert(entry(story, obj) + 4);
                        }
                        self.actions
                            .entry(obj)
                            .or_default()
                            .insert((action, indirect.clone()));
                    }
                }
                let rooms = eq(16);
                for &(verb, row) in &tables.rows {
                    if row[0] == 0
                        && tables.actions[usize::from(row[7])] == routine
                        && let Some(cmd) = tables.template(verb, &row)
                    {
                        for &room in &rooms {
                            self.local
                                .entry(room.into())
                                .or_default()
                                .insert(cmd.clone());
                        }
                    }
                }
                let forms = tables
                    .rows
                    .iter()
                    .filter(|(_, row)| {
                        actions.contains(&row[7]) || tables.actions[usize::from(row[7])] == routine
                    })
                    .filter_map(|(verb, row)| tables.template(*verb, row))
                    .collect::<BTreeSet<_>>();
                effects.push(json!({"object":object,"exit_global":gate,"handlers":actors,"effect":i.to_string(),"forms":forms,"rooms":rooms,"direct":direct,"indirect":indirect,"guards":tests.into_iter().map(|(i,b)|describe(i,b)).collect::<Vec<_>>()}));
            }
        }
        Ok(effects)
    }

    pub(super) fn loses_points(&self, parent: &State, next: &State) -> bool {
        let base = |s: &State| {
            i16::from_be_bytes([s.memory[self.base_score], s.memory[self.base_score + 1]])
        };
        base(next) < base(parent)
    }
    pub(super) fn context(&self, state: &State) -> Vec<u8> {
        self.track.iter().map(|&addr| state.memory[addr]).collect()
    }

    pub(super) fn extend(&self, g: &Generator, state: &State, actions: &mut Vec<String>) {
        if let Ok(w) = World::read(&state.memory) {
            if w.room == self.ending_room {
                actions.extend(self.ending_commands.iter().cloned());
            }
            if let Some(local) = self.local.get(&w.room) {
                actions.extend(local.iter().cloned());
            }
        }
        g.grammar
            .as_ref()
            .unwrap()
            .guarded(&state.memory, &self.actions, actions);
    }
}
#[derive(Default, serde::Serialize)]
pub(super) struct Triage {
    pub executed: usize,
    pub turns: usize,
    pub retained: usize,
    pub novelty_pruned: usize,
    pub point_losses: usize,
    pub terminal: usize,
    pub rooms: usize,
    pub last_gain: usize,
    pub stop: &'static str,
}

pub struct Objective {
    pub(super) triage: Triage,
    pub rules: Arc<Rules>,
    best: u16,
    path: Vec<String>,
}
fn score(s: &State) -> u16 {
    let p = global(&s.memory, 17);
    u16::from_be_bytes([s.memory[p], s.memory[p + 1]])
}
impl Objective {
    pub(super) fn record(
        &mut self,
        s: &State,
        nodes: &[Node],
        mut parent: usize,
        action: &str,
        p: &Progress,
    ) -> (usize, usize) {
        let points = (score(s) as i16).max(0) as u16;
        if points > self.best {
            self.best = points;
            self.triage.last_gain = self.triage.turns;
            self.path.clear();
            self.path.push(action.into());
            while let Some((prev, cmd)) = &nodes[parent].parent {
                self.path.push(cmd.clone());
                parent = *prev;
            }
            self.path.reverse();
            eprintln!(
                "best score={points} moves={} states={}",
                self.path.len(),
                nodes.len()
            );
        }
        (points.into(), p.deposited.len())
    }
}
fn generator(story: &[u8], vm: &crate::Vm, prompt_words: PromptWords) -> Result<Generator> {
    Ok(Generator {
        prompt_words,
        actors: None,
        actions: Vec::new(),
        expedition: vm.find_yourself().map(|id| id as u8),
        grammar: Some(Grammar::parse(story, vm.entries())?),
    })
}

fn attempt(story: &[u8], ending: &str, limit: usize, mut rules: Rules) -> Result<Value> {
    ensure!(limit > 0, "expected positive state budget");
    let seed = 1;
    let make = || {
        let mut vm = machine(story, seed);
        crate::frotz::configure(&mut vm, seed);
        vm
    };
    let mut vm = make();
    let goal = Goal::Text(ending.into());
    let Outcome::Next(start) = advance(&mut vm, &goal, false)? else {
        anyhow::bail!("no prompt")
    };
    let mut search = Search {
        offsets: Default::default(),
        state_limit: limit,
        causal: None,
        generator: generator(
            story,
            &vm,
            if cfg!(feature = "prompt-words") {
                std::mem::take(&mut rules.prompt_words)
            } else {
                Default::default()
            },
        )?,
        relations: None,
        treasures: Some(Treasures::parse(story, &vm)?),
        mode: Mode::WidthOne,
        workers: (0..rayon::current_num_threads()).map(|_| make()).collect(),
        goal,
    };
    let mut objective = Objective {
        rules: Arc::new(rules),
        triage: Triage {
            retained: 1,
            rooms: 1,
            stop: "frontier",
            ..Default::default()
        },
        best: 0,
        path: Vec::new(),
    };
    let solution = search.pass(
        start.clone(),
        limit.saturating_add(1),
        Mode::WidthOne,
        &mut BTreeSet::new(),
        Some(&mut objective),
        None,
    )?;
    let won = solution.is_some();
    let path = solution.unwrap_or(objective.path);
    let mut state = start;
    for (step, cmd) in path.iter().enumerate() {
        match play(&mut vm, &state, cmd, &search.goal, false)? {
            Outcome::Next(s) if !won || step + 1 < path.len() => state = s,
            Outcome::Hit if won && step + 1 == path.len() => {
                break;
            }
            _ => anyhow::bail!("replay mismatch at {step}"),
        }
    }
    ensure!(
        won || score(&state) == objective.best,
        "score replay mismatch"
    );
    Ok(json!({
        "story_sha256": format!("{:x}", Sha256::digest(story)),
        "seed": seed,
        "state_limit": limit,
        "won": won,
        "score": score(&state),
        "commands": path,
        "deposited": search.progress(&state).deposited,
        "triage": objective.triage,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_budget_accounts_for_ordered_probes() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        for limit in [1, 32] {
            let result = report(&story, "Inside the Barrow", Some(limit))?;
            let search = &result["search"];
            let stats = &search["triage"];
            let count = |field: &str| stats[field].as_u64().unwrap();
            assert_eq!(search["won"], false);
            assert_eq!(stats["stop"], "budget");
            assert_eq!(count("retained"), limit as u64);
            assert_eq!(
                count("turns"),
                count("retained")
                    + count("novelty_pruned")
                    + count("point_losses")
                    + count("terminal")
            );
            assert!(count("executed") >= count("turns"));
            assert!(count("last_gain") <= count("turns"));
            assert_eq!(count("last_gain") == 0, search["score"] == 0);
            if limit == 1 {
                assert_eq!(count("rooms"), 1);
            } else {
                assert!(count("rooms") > 1);
                assert!(count("novelty_pruned") > 0);
            }
        }
        Ok(())
    }

    #[test]
    fn prompt_words_follow_the_dictionary() -> Result<()> {
        let mut story = std::fs::read("target/zork1.z3")?;
        let ending = "Inside the Barrow";
        let words = prompt_words(&story, ending)?;
        let (&pc, _) = words
            .iter()
            .find(|(_, names)| names.contains("echo"))
            .unwrap();
        let vm = machine(&story, 1);
        let entries = vm.entries();
        for offset in 0..4 {
            story.swap(entries["echo"] + offset, entries["lamp"] + offset);
        }
        let changed = prompt_words(&story, ending)?;
        assert!(changed[&pc].contains("lamp"));
        assert!(!changed[&pc].contains("echo"));
        Ok(())
    }

    #[test]
    fn loud_room_prompt_words() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let ending = "Inside the Barrow";
        let (_, rules) = analyze(&story, ending)?;
        let mut vm = machine(&story, 1);
        crate::frotz::configure(&mut vm, 1);
        let goal = Goal::Text(ending.into());
        let Outcome::Next(start) = advance(&mut vm, &goal, false)? else {
            anyhow::bail!("no prompt")
        };
        let player = vm.find_yourself().unwrap() as u8;
        let generator = generator(&story, &vm, rules.prompt_words.clone())?;
        let mut step = |state: &State, cmd: &str| -> Result<State> {
            let Outcome::Next(next) = play(&mut vm, state, cmd, &goal, false)? else {
                anyhow::bail!("unexpected end after {cmd}")
            };
            Ok(next)
        };
        let mut loud = start.clone();
        for cmd in include_str!("../tests/loud.txt").lines() {
            loud = step(&loud, cmd)?;
        }
        let mut commands = generator.commands(&loud);
        rules.extend(&generator, &loud, &mut commands);
        assert_eq!(commands.iter().filter(|c| *c == "echo").count(), 1);
        let bar = 201;
        assert_ne!(crate::parent(&step(&loud, "get bar")?.memory, bar), player);
        let quiet = step(&loud, "echo")?;
        assert_eq!(crate::parent(&step(&quiet, "get bar")?.memory, bar), player);
        assert!(!generator.commands(&quiet).iter().any(|c| c == "echo"));
        assert_eq!(generator.with_prompt_words(&loud, vec![]), ["echo"]);
        assert!(generator.with_prompt_words(&quiet, vec![]).is_empty());
        assert_eq!(rules.context(&loud), rules.context(&quiet));
        let initial = World::read(&start.memory)?;
        let mut index = crate::Novelty::new(false);
        index.admit(&initial, &World::read(&loud.memory)?);
        assert!(index.admit(&initial, &World::read(&quiet.memory)?));
        Ok(())
    }

    #[test]
    #[ignore = "full grammar search runs in release CI"]
    fn loud_room_deposit() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let path = crate::solve(
            &story,
            Goal::parse("in=platinum bar:trophy case")?,
            13,
            1,
            [
                "--frotz",
                "--iw1",
                "--explore",
                "--from=tests/loud.txt",
                "--prompt-words=Inside the Barrow",
            ]
            .map(String::from)
            .into(),
        )?;
        assert_eq!(path.first().map(String::as_str), Some("echo"));
        Ok(())
    }

    #[test]
    fn ending_slice() -> Result<()> {
        let mut story = std::fs::read("target/zork1.z3")?;
        let ending = "Inside the Barrow";
        let result = report(&story, ending, None)?;
        assert_eq!(result["score"], 350);
        assert_eq!(result["entrance"]["global"], 107);
        assert_eq!(result["ending"]["room"], "Stone Barrow");
        assert_eq!(
            result["entrance"]["conditional_suffixes"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        let producers = result["producers"].as_array().unwrap();
        assert!(producers.iter().any(|p| p["exit_global"] == 10
            && p["rooms"] == json!([78])
            && p["forms"] == json!(["odysse"])));
        let rope = producers.iter().find(|p| p["exit_global"] == 99).unwrap();
        assert_eq!(rope["forms"], json!(["tie <direct> to <indirect>"]));
        assert_eq!(rope["indirect"], json!([57]));
        let dig = producers.iter().find(|p| p["object"] == 126).unwrap();
        assert_eq!(dig["indirect"], json!([132]));
        assert!(
            dig["guards"]
                .as_array()
                .unwrap()
                .iter()
                .any(|g| g["instruction"].as_str().unwrap().contains("inc_chk")
                    && g["required"] == false)
        );
        assert!(report(&story, "absent ending", None).is_err());
        let guard = result["producer"]["guards"][0]["pc"].as_u64().unwrap() as usize;
        story[guard + 4] ^= 1;
        assert!(
            report(&story, ending, None)
                .unwrap_err()
                .to_string()
                .contains("score budget")
        );
        Ok(())
    }
}

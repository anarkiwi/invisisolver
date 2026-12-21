//! Backward slice from an inline ZIL ending through conditional room exits.
use crate::{
    Generator, Goal, Mode, Node, Outcome, Progress, Search, State, Vm, advance, entry,
    grammar::Grammar, grammar::properties, machine, novelty::World, play, syntax,
    treasure::Treasures,
};
use anyhow::{Context, Result, ensure};
use encrusted_heart::instruction::{
    Instruction,
    Opcode::*,
    Operand::{self, *},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) fn literal(o: &Operand) -> Option<u16> {
    match o {
        Small(x) => Some((*x).into()),
        Large(x) => Some(*x),
        Variable(_) => None,
    }
}

fn edges(i: &Instruction) -> Vec<usize> {
    match i.opcode {
        OP0_176 | OP0_177 | OP0_179 | OP0_183 | OP0_184 | OP0_186 | OP1_139 => vec![],
        OP1_140 => literal(&i.operands[0])
            .map(|v| i.next.wrapping_add_signed(v as i16 as isize - 2))
            .into_iter()
            .collect(),
        _ => std::iter::once(i.next)
            .chain(i.branch.as_ref().and_then(|b| b.address))
            .collect(),
    }
}

pub(crate) struct Routine {
    start: usize,
    pub(crate) code: BTreeMap<usize, Instruction>,
}
impl Routine {
    pub(crate) fn decode(vm: &Vm, story: &[u8], base: usize, pending: &mut Vec<usize>) -> Self {
        let start = base + 1 + 2 * story[base] as usize;
        let mut code = BTreeMap::new();
        let mut queue = vec![start];
        while let Some(pc) = queue.pop() {
            if code.contains_key(&pc) {
                continue;
            }
            let i = vm.decode_instruction(pc);
            if i.opcode == VAR_224
                && let Some(addr) = literal(&i.operands[0])
                && addr != 0
            {
                pending.push(2 * usize::from(addr));
            }
            queue.extend(edges(&i));
            code.insert(pc, i);
        }
        Self { start, code }
    }

    fn reachable(&self, target: usize, skip: (usize, usize)) -> bool {
        let mut queue = vec![self.start];
        let mut seen = BTreeSet::new();
        while let Some(pc) = queue.pop() {
            if pc == target {
                return true;
            }
            if seen.insert(pc) {
                for (index, next) in edges(&self.code[&pc]).into_iter().enumerate() {
                    if (pc, index) != skip {
                        queue.push(next);
                    }
                }
            }
        }
        false
    }

    pub(crate) fn guards(&self, target: usize) -> Vec<(&Instruction, bool)> {
        let mut tests = Vec::new();
        for (&pc, i) in &self.code {
            if let Some(branch) = &i.branch {
                for branch_edge in 0..edges(i).len() {
                    if !self.reachable(target, (pc, branch_edge)) {
                        tests.push((i, (branch_edge == 1) == (branch.condition == 1)));
                    }
                }
            }
        }
        tests
    }
}

fn describe(i: &Instruction, required: bool) -> Value {
    json!({"pc":i.addr,"instruction":i.to_string(),"required":required})
}

fn global(story: &[u8], var: u8) -> usize {
    usize::from(u16::from_be_bytes([story[12], story[13]])) + 2 * usize::from(var - 16)
}

pub fn report(story: &[u8], ending: &str, budget: Option<usize>) -> Result<Value> {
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
    let effects = rules.regress(story, &routines, &handlers, &tables, &gates)?;
    let search = budget
        .map(|limit| attempt(story, ending, limit, rules))
        .transpose()?;
    Ok(
        json!({"sources":sources,"producers":effects,"search":search,"ending":{"text":ending,"pc":pc,"room":names[0],"guards":guards},"entrance":{"from":names[1],"global":flag-16,"conditional_suffixes":suffixes},"producer":{"routine":base,"pc":store,"guards":tests.iter().map(|(i,b)|describe(i,*b)).collect::<Vec<_>>()},"score":threshold}),
    )
}

pub type Bindings = BTreeMap<u8, BTreeSet<(u8, BTreeSet<u8>)>>;
#[derive(Default)]
pub struct Rules {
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
pub struct Objective {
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
fn attempt(story: &[u8], ending: &str, limit: usize, rules: Rules) -> Result<Value> {
    ensure!(limit > 0, "expected positive state budget");
    let make = || {
        let mut vm = machine(story, 1);
        crate::frotz::configure(&mut vm, 1);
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
        generator: Generator {
            actors: None,
            actions: Vec::new(),
            expedition: vm.find_yourself().map(|id| id as u8),
            grammar: Some(Grammar::parse(story, vm.entries())?),
        },
        relations: None,
        treasures: Some(Treasures::parse(story, &vm)?),
        mode: Mode::WidthOne,
        workers: (0..rayon::current_num_threads()).map(|_| make()).collect(),
        goal,
    };
    let mut objective = Objective {
        rules: Arc::new(rules),
        best: 0,
        path: Vec::new(),
    };
    let solution = search.pass(
        start.clone(),
        limit.saturating_add(1),
        Mode::WidthOne,
        &mut BTreeSet::new(),
        Some(&mut objective),
    )?;
    let won = solution.is_some();
    let path = solution.unwrap_or(objective.path);
    let mut state = start;
    for (step, cmd) in path.iter().enumerate() {
        match play(&mut vm, &state, cmd, &search.goal, false)? {
            Outcome::Next(s) => state = s,
            Outcome::Hit if won && step + 1 == path.len() => {
                return Ok(json!({"won":true,"commands":path}));
            }
            _ => anyhow::bail!("replay mismatch at {step}"),
        }
    }
    ensure!(
        !won && score(&state) == objective.best,
        "score replay mismatch"
    );
    Ok(
        json!({"won":false,"score":objective.best,"commands":path,"deposited":search.progress(&state).deposited}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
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

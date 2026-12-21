//! Lift straight-line ZIL object effects and conditional exits into guarded assignments.
mod plan;
use crate::{
    Goal, Outcome, Vm, advance, entry,
    grammar::{Grammar, properties},
    machine,
    novelty::World,
    parent, play,
    syntax::{self, Tables},
    victory::{Routine, literal},
};
use anyhow::{Context, Result, bail, ensure};
use encrusted_heart::instruction::{Instruction, Opcode::*, Operand::Variable};
use plan::{Model, Rule};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn word(s: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([s[at], s[at + 1]])
}
fn global(s: &[u8], v: u8) -> usize {
    word(s, 12) as usize + 2 * (v as usize - 16)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Global(u8),
    Parent(u8),
    Attr(u8, u8),
    Prop(u8, u8),
    Won,
}
use Cell::*;
impl Cell {
    fn read(self, s: &[u8]) -> Result<u16> {
        Ok(match self {
            Global(v) => word(s, global(s, v)),
            Parent(o) => parent(s, o).into(),
            Attr(o, b) => ((s[entry(s, o) + usize::from(b / 8)] >> (7 - b % 8)) & 1).into(),
            Prop(o, p) => {
                let (_, b) = properties(s, entry(s, o))
                    .find(|&(id, _)| id == p)
                    .context("missing property")?;
                match b.len() {
                    1 => b[0].into(),
                    2 => word(b, 0),
                    _ => bail!("non-scalar property"),
                }
            }
            Won => 0,
        })
    }
}
#[derive(Default)]
struct Draft {
    cells: Vec<Cell>,
    rules: Vec<Rule>,
    timer: Option<(usize, u16, usize, u8)>,
}
impl Draft {
    fn slot(&mut self, c: Cell) -> usize {
        if let Some(i) = self.cells.iter().position(|&x| x == c) {
            return i;
        }
        self.cells.push(c);
        self.cells.len() - 1
    }
    fn add(&mut self, command: String, guard: Vec<(Cell, u16)>, set: Vec<(Cell, u16)>) {
        let guard = guard.into_iter().map(|(c, v)| (self.slot(c), v)).collect();
        let set = set.into_iter().map(|(c, v)| (self.slot(c), v)).collect();
        self.rules.push(Rule {
            command,
            guard,
            set,
        });
    }
    fn project(&self, s: &[u8]) -> Result<Vec<u16>> {
        let mut state = self
            .cells
            .iter()
            .map(|c| c.read(s))
            .collect::<Result<Vec<_>>>()?;
        if let Some((i, _, base, index)) = self.timer
            && state[i] != 0
        {
            state[i] = word(s, base + 2 * usize::from(Global(index).read(s)?));
        }
        Ok(state)
    }
    fn model(&self, s: &[u8]) -> Result<Model> {
        let mut rules = Vec::new();
        for r in &self.rules {
            let mut r = r.clone();
            if let Some((i, duration, _, _)) = self.timer {
                for (k, x) in &mut r.set {
                    if *k == i && *x == 1 {
                        *x = duration
                    }
                }
                if let Some(pos) = r.guard.iter().position(|&p| p == (i, 1)) {
                    for t in 1..=duration {
                        r.guard[pos].1 = t;
                        rules.push(r.clone());
                    }
                    continue;
                }
            }
            rules.push(r);
        }
        Ok(Model {
            initial: self.project(s)?,
            rules,
            timer: self.timer.map(|x| x.0),
            goal: (
                self.cells
                    .iter()
                    .position(|&c| c == Won)
                    .context("no matching handler ending")?,
                1,
            ),
        })
    }
}

fn byte(i: &Instruction, n: usize) -> Option<u8> {
    literal(i.operands.get(n)?)?.try_into().ok()
}
fn effect(i: &Instruction) -> Option<(Cell, u16)> {
    let x = byte(i, 0)?;
    Some(match i.opcode {
        OP2_13 if x >= 16 => (Global(x), literal(&i.operands[1])?),
        OP2_11 | OP2_12 => (Attr(x, byte(i, 1)?), u16::from(i.opcode == OP2_11)),
        VAR_227 => (Prop(x, byte(i, 1)?), literal(&i.operands[2])?),
        OP1_137 => (Parent(x), 0),
        OP2_14 => (Parent(x), byte(i, 1)?.into()),
        _ => return None,
    })
}

fn command(t: &Tables, action: u8, a: &str, b: Option<&str>) -> Result<(String, bool)> {
    let (v, r) = t
        .rows
        .iter()
        .find(|(_, r)| r[7] == action && r[0] == 1 + u8::from(b.is_some()))
        .context("missing action form")?;
    let mut words = vec![t.verbs[v][0]];
    for (prep, name) in [(r[1], Some(a)), (r[2], b)] {
        if let Some(name) = name {
            if prep != 0 {
                words.push(t.preps[&prep][0]);
            }
            words.push(name);
        }
    }
    const SF_TAKE: u8 = 8;
    Ok((words.join(" "), r[5] & SF_TAKE != 0))
}

fn timer(vm: &Vm, s: &[u8], r: &Routine, v: u8) -> Option<(u16, usize, u8)> {
    for call in r
        .code
        .values()
        .filter(|i| i.opcode == VAR_224 && i.operands.len() == 3)
    {
        let callback = usize::from(literal(&call.operands[1])?) * 2;
        if callback < word(s, 4) as usize || *s.get(callback)? > 15 {
            continue;
        }
        let reset = Routine::decode(vm, s, callback, &mut vec![]);
        if !reset
            .code
            .values()
            .any(|i| effect(i) == Some((Global(v), 0)))
        {
            continue;
        }
        let queue = Routine::decode(
            vm,
            s,
            2 * usize::from(literal(&call.operands[0])?),
            &mut vec![],
        );
        for i in queue.code.values() {
            if i.opcode == VAR_225
                && let [base, Variable(idx @ 16..), Variable(2)] = i.operands.as_slice()
            {
                return Some((
                    literal(&call.operands[2])?.checked_sub(1)?,
                    literal(base)?.into(),
                    *idx,
                ));
            }
        }
    }
    None
}

fn infer(s: &[u8], vm: &Vm, mem: &[u8], goal: &str) -> Result<Draft> {
    let t = syntax::parse(s, vm.entries())?;
    let g = Grammar::parse(s, vm.entries())?;
    let n = (World::read(s)?.objects.len() / 9) as u8;
    let ids = 1..=n;
    let start_room = World::read(mem)?.room;
    let player = ids
        .clone()
        .find(|&o| parent(s, o) == 0 && u16::from(parent(mem, o)) == start_room)
        .context("no player placed at startup")?;
    let rooms = parent(mem, parent(mem, player));
    let room = |o: u8| parent(mem, o) == rooms;
    let name = |o: u8| {
        let nouns = &g.nouns[o as usize];
        let noun = nouns.first().context("unnamed object")?;
        Ok::<_, anyhow::Error>(
            if g.nouns.iter().filter(|list| list.contains(noun)).count() > 1 {
                vm.get_object_name(o.into())
            } else {
                noun.clone()
            },
        )
    };
    let mut props = BTreeMap::<u8, Vec<(u8, usize)>>::new();
    for id in ids.clone() {
        for (p, b) in properties(s, entry(s, id)) {
            if b.len() == 2 && word(b, 0) != 0 {
                props
                    .entry(p)
                    .or_default()
                    .push((id, usize::from(word(b, 0)) * 2));
            }
        }
    }
    let high = word(s, 4) as usize;
    props.retain(|_, entries| {
        entries
            .iter()
            .all(|&(_, pc)| pc >= high && s.get(pc).is_some_and(|&b| b <= 15))
    });
    ensure!(
        props.len() == 1,
        "ambiguous routine property {:?}",
        props.keys()
    );
    let handlers = props.into_values().next().unwrap();
    let mut d = Draft::default();
    let here = Parent(player);
    for from in ids.clone().filter(|&o| room(o)) {
        for (p, b) in properties(s, entry(s, from)) {
            let Some(dir) = t.directions.get(&p) else {
                continue;
            };
            let mut guard = vec![(here, from.into())];
            match b {
                [_] => {}
                [_, v, _, _] if *v >= 16 => guard.push((Global(*v), 1)),
                _ => bail!("unsupported exit"),
            }
            d.add(dir[0].into(), guard, vec![(here, b[0].into())]);
        }
    }
    let syntax = |verb: &str| {
        t.rows
            .iter()
            .find(|(v, r)| t.verbs[v].contains(&verb) && r[0] == 1 && r[1] == 0)
            .map(|(_, r)| r)
            .context("missing standard syntax")
    };
    let open = syntax("open")?;
    let take = syntax("take")?;
    let unlock = t
        .rows
        .iter()
        .find(|(v, _)| t.verbs[v].contains(&"unlock"))
        .context("no lock syntax")?
        .1;
    let opener = Routine::decode(vm, s, t.actions[open[7] as usize], &mut vec![]);
    let (direct, opened) = opener
        .code
        .values()
        .find_map(|i| {
            if i.opcode == OP2_11
                && let Variable(v) = i.operands[0]
            {
                let flag = byte(i, 1)?;
                if opener
                    .code
                    .values()
                    .any(|j| j.opcode == OP2_10 && byte(j, 1) == Some(flag))
                {
                    return Some((v, flag));
                }
            }
            None
        })
        .context("missing open attribute")?;
    let verb = direct - 1;
    let indirect = direct + 1;
    let mut pickups = BTreeMap::new();
    for o in ids.clone() {
        let loc = parent(mem, o);
        if loc == 0 || g.nouns[o as usize].is_empty() {
            continue;
        }
        if room(loc) && Attr(o, open[3]).read(mem)? == 1 {
            d.add(
                format!("open {}", name(o)?),
                vec![(here, loc.into()), (Attr(o, unlock[3]), 0)],
                vec![(Attr(o, opened), 1)],
            );
        }
        if Attr(o, take[3]).read(mem)? == 1 {
            let mut guard = vec![(Parent(o), loc.into())];
            if room(loc) {
                guard.push((here, loc.into()));
            } else if Attr(loc, open[3]).read(mem)? == 1 {
                guard.extend([(here, parent(mem, loc).into()), (Attr(loc, opened), 1)]);
            } else {
                continue;
            }
            pickups.insert(o, guard.clone());
            d.add(
                format!("take {}", name(o)?),
                guard,
                vec![(Parent(o), player.into())],
            );
        }
    }
    for (owner, base) in handlers {
        if !room(owner) && (parent(mem, owner) == 0 || !room(parent(mem, owner))) {
            continue;
        }
        let r = Routine::decode(vm, s, base, &mut vec![]);
        let mut effects = BTreeMap::<u8, (usize, Vec<(Cell, u16)>)>::new();
        for i in r.code.values() {
            let Some(write) = effect(i).or_else(|| {
                i.text
                    .as_ref()
                    .is_some_and(|x| x.contains(goal))
                    .then_some((Won, 1))
            }) else {
                continue;
            };
            let guards = r.guards(i.addr);
            let Some(action) = guards.iter().find_map(|(j, yes)| {
                (*yes && j.opcode == OP2_1 && matches!(j.operands[0],Variable(v) if v==verb))
                    .then(|| byte(j, 1))
                    .flatten()
            }) else {
                continue;
            };
            let row = effects.entry(action).or_insert((i.addr, vec![]));
            row.1.push(write);
        }
        for (action, (pc, set)) in effects {
            let mut guard = vec![(
                here,
                if room(owner) {
                    owner
                } else {
                    parent(mem, owner)
                }
                .into(),
            )];
            if Attr(owner, take[3]).read(mem)? == 1 {
                guard = vec![(Parent(owner), player.into())];
            }
            let mut a = owner;
            let mut b = None;
            for (i, yes) in r.guards(pc) {
                match i.opcode {
                    OP2_1 if yes && i.operands.len() == 2 => {
                        let obj = byte(i, 1).context("variable comparison")?;
                        match i.operands[0] {
                            Variable(v) if v == direct => a = obj,
                            Variable(v) if v == indirect => b = Some(obj),
                            _ => {}
                        }
                    }
                    OP2_6 if yes => {
                        let obj = byte(i, 0).context("dynamic object")?;
                        let dest = byte(i, 1).context("dynamic destination")?;
                        guard.push((Parent(obj), dest.into()));
                        if dest != player {
                            d.add(
                                format!("put {} in {}", name(obj)?, name(dest)?),
                                vec![
                                    (here, parent(mem, dest).into()),
                                    (Parent(obj), player.into()),
                                ],
                                vec![(Parent(obj), dest.into())],
                            );
                        }
                    }
                    OP1_128 => {
                        let cell = match i.operands[0] {
                            Variable(v @ 16..) => Global(v),
                            Variable(0) => {
                                let j = r
                                    .code
                                    .range(..i.addr)
                                    .next_back()
                                    .context("missing stack producer")?
                                    .1;
                                ensure!(j.opcode == OP2_17, "unsupported stack test");
                                Prop(
                                    byte(j, 0).context("dynamic property object")?,
                                    byte(j, 1).context("dynamic property")?,
                                )
                            }
                            _ => bail!("unknown zero test"),
                        };
                        guard.push((cell, u16::from(!yes)));
                    }
                    OP2_10 => guard.push((
                        Attr(
                            byte(i, 0).context("dynamic attribute object")?,
                            byte(i, 1).context("dynamic attribute")?,
                        ),
                        u16::from(yes),
                    )),
                    _ => {}
                }
            }
            for &(cell, x) in &set {
                if let Global(v) = cell
                    && x == 1
                    && let Some((duration, table, index)) = timer(vm, s, &r, v)
                {
                    d.timer = Some((d.slot(cell), duration, table, index));
                }
            }
            if let Some(obj) = b
                && obj != owner
            {
                guard.push((Parent(obj), player.into()));
            }
            let (cmd, implicit) =
                command(&t, action, &name(a)?, b.map(name).transpose()?.as_deref())?;
            let held = (Parent(a), player.into());
            if implicit
                && guard.contains(&held)
                && let Some(pre) = pickups.get(&a)
            {
                let mut combined = pre.clone();
                combined.extend(guard.iter().copied().filter(|&test| test != held));
                let mut effects = vec![held];
                effects.extend_from_slice(&set);
                d.add(cmd.clone(), combined, effects);
            }
            d.add(cmd, guard, set);
        }
    }
    Ok(d)
}
pub fn report(s: &[u8], goal: &str) -> Result<Value> {
    ensure!(!goal.is_empty(), "empty ending");
    let mut vm = machine(s, 1);
    let target = Goal::Text(goal.into());
    let Outcome::Next(mut prompt) = advance(&mut vm, &target, false)? else {
        bail!("no prompt")
    };
    let d = infer(s, &vm, &prompt.memory, goal)?;
    let m = d.model(&prompt.memory)?;
    let path = m.solve(1_000_000)?;
    let mut state = m.initial.clone();
    let mut commands = vec![];
    let mut alternatives = 0;
    let mut won = false;
    let start = std::time::Instant::now();
    for &id in &path {
        let mut chosen = None;
        for (other, rule) in m.rules.iter().enumerate() {
            let Some(expected) = m.step(&state, other) else {
                continue;
            };
            let next = match play(&mut vm, &prompt, &rule.command, &target, false)? {
                Outcome::Hit if expected[m.goal.0] == m.goal.1 => None,
                Outcome::Next(p) => {
                    let actual = d.project(&p.memory)?;
                    ensure!(
                        actual == expected,
                        "projection mismatch for {} after {commands:?}: expected {expected:?}, got {actual:?} for {:?}",
                        rule.command,
                        d.cells
                    );
                    Some(p)
                }
                _ => bail!(
                    "unexpected terminal for {} after {commands:?}",
                    rule.command
                ),
            };
            if other == id {
                chosen = Some((expected, next));
            } else {
                alternatives += 1;
            }
        }
        let (expected, next) = chosen.context("inapplicable plan step")?;
        state = expected;
        commands.push(&m.rules[id].command);
        if let Some(p) = next {
            prompt = p;
        } else {
            ensure!(commands.len() == path.len(), "unexpected early victory");
            won = true;
        }
    }
    ensure!(won, "no victory");
    let verified = commands.len() + alternatives;
    eprintln!(
        "verified steps={}/{} alternatives={alternatives} {:.0} transitions/s",
        commands.len(),
        path.len(),
        verified as f64 / start.elapsed().as_secs_f64()
    );
    let rules = m
        .rules
        .iter()
        .map(|r| json!({"command":r.command,"guard":r.guard,"set":r.set}))
        .collect::<Vec<_>>();
    Ok(json!({
        "model":{"initial":m.initial,"rules":rules,"goal":m.goal,"timer":m.timer},
        "bindings":d.cells.iter().map(|x|format!("{x:?}")).collect::<Vec<_>>(),
        "commands":commands,
        "won":won,
        "verified_steps":path.len(),
        "verified_alternatives":alternatives
    }))
}

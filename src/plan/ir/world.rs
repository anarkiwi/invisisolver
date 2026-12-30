//! Actor-specific movement and access through the live containment tree.
use super::{
    Code, Leaf, Vm, aliases, container_gate, goal, guards, literal, nouns, objects, role, rows,
};
use anyhow::Result;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

type Gate = (u16, u8, bool);
struct Pickup {
    command: usize,
    tests: Vec<Gate>,
}

struct Edge {
    to: u16,
    direction: usize,
    gate: Option<Gate>,
    intercepted: Option<u16>,
}

#[derive(Default)]
pub(super) struct Actor {
    prefix: String,
    commands: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct World {
    pub(super) rooms: BTreeSet<u16>,
    exits: BTreeMap<u16, Vec<Edge>>,
    pub(super) actors: BTreeMap<u16, Actor>,
    words: BTreeMap<String, usize>,
    names: HashMap<String, u16>,
    gates: BTreeMap<Gate, usize>,
    containers: BTreeMap<u16, Gate>,
    take: HashMap<(u16, u16), Vec<Pickup>>,
    can_insert: bool,
    insert: HashMap<(u16, u16), Vec<usize>>,
    reveal: HashMap<u16, (Gate, u16, usize)>,
}

impl World {
    fn word(&mut self, command: String) -> usize {
        let id = self.words.len();
        *self.words.entry(command).or_insert(id)
    }

    pub(super) fn edge(
        &mut self,
        from: u64,
        to: u64,
        word: &str,
        gate: Option<(u64, u64, bool)>,
        intercepted: Option<u16>,
    ) {
        let (Ok(from), Ok(to)) = (u16::try_from(from), u16::try_from(to)) else {
            return;
        };
        let gate = match gate {
            Some((id, bit, set)) if (1..=255).contains(&id) && bit < 32 => {
                Some((id as u16, bit as u8, set))
            }
            Some(_) => return,
            None => None,
        };
        self.rooms.extend([from, to]);
        let direction = self.word(word.into());
        self.exits.entry(from).or_default().push(Edge {
            to,
            direction,
            gate,
            intercepted,
        });
    }

    pub(crate) fn compile(
        &mut self,
        intern: &mut impl FnMut(String) -> Result<usize>,
    ) -> Result<()> {
        for actor in self.actors.values_mut() {
            actor.commands.resize(self.words.len(), 0);
            for (word, &id) in &self.words {
                actor.commands[id] = intern(format!("{}{word}", actor.prefix))?;
            }
        }
        self.words.clear();
        Ok(())
    }

    pub(super) fn bind(&mut self, code: &Code, vm: &Vm, targets: &BTreeSet<(u16, u16)>) {
        let (Some(actor), Some(direct)) = (
            role(code.dispatcher, "actor"),
            role(code.dispatcher, "direct"),
        ) else {
            return;
        };
        let mem = vm.memory();
        let primary = goal::global(mem, (actor - 16) as u8) as u16;
        let status = goal::global(mem, 0) as u16;
        let valid = |id: u16| id > 0 && id <= vm.game.objects();
        self.rooms.retain(|&id| valid(id));
        if valid(status) && status != primary {
            self.rooms.insert(status);
        }
        let mut agents = BTreeSet::from([primary]);
        for site in code.bodies.values().flat_map(|b| b.iter()) {
            if site["op"] == "je" && site["operands"][0]["variable"] == actor {
                agents.extend(
                    rows(&site["operands"])
                        .iter()
                        .skip(1)
                        .filter_map(literal)
                        .filter_map(|n| u16::try_from(n).ok()),
                );
            }
        }
        for id in agents {
            if !valid(id) || self.rooms.contains(&id) {
                continue;
            }
            let prefix = if id == primary && status != id {
                String::new()
            } else {
                if !self.rooms.contains(&objects::parent(mem, id)) {
                    continue;
                }
                let Some(noun) = noun(code, id) else { continue };
                format!("{noun}, ")
            };
            self.actors.insert(
                id,
                Actor {
                    prefix,
                    ..Default::default()
                },
            );
        }
        for &id in &self.rooms {
            if let Some(name) = super::object(code.ir, id.into()).and_then(|o| o["name"].as_str()) {
                self.names
                    .entry(name.into())
                    .and_modify(|other| *other = 0)
                    .or_insert(id);
            }
        }
        let mut gates: BTreeSet<_> = self
            .exits
            .values()
            .flatten()
            .filter_map(|e| e.gate)
            .collect();
        if !targets.is_empty() {
            self.inventory(code, vm, targets, actor, direct);
        }
        gates.extend(self.containers.values().copied());
        for gate @ (id, bit, set) in gates {
            if !valid(id) {
                continue;
            }
            let mut rules = vec![];
            code.attribute(id.into(), bit.into(), set, "", &mut rules);
            if let Some(rule) = rules.into_iter().next() {
                let command = self.word(rule.command);
                self.gates.insert(gate, command);
            }
        }
    }

    fn inventory(
        &mut self,
        code: &Code,
        vm: &Vm,
        targets: &BTreeSet<(u16, u16)>,
        actor: u64,
        direct: u64,
    ) {
        let mem = vm.memory();
        let mut container = None;
        let items: BTreeSet<_> = targets.iter().map(|&(item, _)| item).collect();
        for row in code.unary() {
            let Some(body) = handler(code, row) else {
                continue;
            };
            let Some(verb) = aliases(row).next() else {
                continue;
            };
            let helpers = body
                .iter()
                .flat_map(|s| rows(&s["call"]["targets"]))
                .filter_map(|t| code.bodies.get(&t.as_u64()?).copied());
            for body in std::iter::once(body).chain(helpers) {
                for site in moves(body, direct, actor) {
                    if let Some((kind, open)) = container_gate(body, direct)
                        && kind < 32
                        && open < 32
                    {
                        container = Some((kind as u8, open as u8));
                    }
                    for &item in &items {
                        let Some(n) = noun(code, item) else { continue };
                        let command = self.word(format!("{verb} {n}"));
                        for &who in self.actors.keys() {
                            if let Some(tests) =
                                pickup_tests(body, site, [(actor, who), (direct, item)])
                            {
                                self.take
                                    .entry((who, item))
                                    .or_default()
                                    .push(Pickup { command, tests });
                            }
                        }
                    }
                }
            }
            for site in body {
                for effect in rows(&site["effects"]) {
                    let Some(Leaf::Flag(item, bit, false)) = super::timer::fact(effect) else {
                        continue;
                    };
                    if bit >= 32 || !items.contains(&item) {
                        continue;
                    }
                    let mut tests = guards(body, site).filter(|(_, when)| *when).map(|(t, _)| t);
                    if tests.clone().any(|t| {
                        t["op"] == "test_attr"
                            && literal(&t["operands"][0]) == Some(item.into())
                            && literal(&t["operands"][1]) == Some(bit.into())
                    }) && let Some(target) = tests.find_map(|t| direct_binding(t, direct))
                        && target > 0
                        && target <= vm.game.objects()
                        && let Some(n) = noun(code, target)
                    {
                        let cmd = self.word(format!("{verb} {n}"));
                        self.reveal.insert(item, ((item, bit, false), target, cmd));
                    }
                }
            }
        }
        if let Some((kind, open)) = container {
            for id in 1..=vm.game.objects() {
                if objects::flag(mem, id, kind) {
                    self.containers.insert(id, (id, open, true));
                }
            }
        }
        if let Some(indirect) = role(code.dispatcher, "indirect") {
            for row in rows(&code.ir["syntax"]["alternatives"]) {
                let [first, second] = rows(&row["slots"]) else {
                    continue;
                };
                if !first["preposition"].is_null() {
                    continue;
                }
                let (Some(body), Some(verb), Some(prep)) = (
                    handler(code, row),
                    aliases(row).next(),
                    aliases(second).next(),
                ) else {
                    continue;
                };
                if moves(body, direct, indirect).next().is_none() {
                    continue;
                }
                self.can_insert = true;
                for &(item, dest) in targets {
                    if dest == 0 {
                        continue;
                    }
                    if self.actors.contains_key(&dest) || self.rooms.contains(&dest) {
                        continue;
                    }
                    let (Some(a), Some(b)) = (noun(code, item), noun(code, dest)) else {
                        continue;
                    };
                    let cmd = self.word(format!("{verb} {a} {prep} {b}"));
                    self.insert.entry((item, dest)).or_default().push(cmd);
                }
            }
        }
    }

    // Dijkstra with one command per exit and one for an unmet gate.
    fn route(&self, mem: &[u8], actor: u16, from: u16, to: u16) -> Option<Vec<usize>> {
        if from == to {
            return Some(vec![]);
        }
        let mut pending = BinaryHeap::from([Reverse((0, from))]);
        let mut dist = HashMap::from([(from, 0)]);
        let mut prev = HashMap::new();
        while let Some(Reverse((cost, room))) = pending.pop() {
            if room == to {
                break;
            }
            if dist[&room] != cost {
                continue;
            }
            for edge in self.exits.get(&room).into_iter().flatten() {
                if edge.intercepted == Some(actor) {
                    continue;
                }
                let gate = edge.gate.filter(|&g| !holds(mem, g));
                if gate.is_some_and(|g| !self.gates.contains_key(&g)) {
                    continue;
                }
                let next = cost + 1 + usize::from(gate.is_some());
                if dist.get(&edge.to).is_none_or(|&d| next < d) {
                    dist.insert(edge.to, next);
                    prev.insert(edge.to, (room, edge.direction, gate));
                    pending.push(Reverse((next, edge.to)));
                }
            }
        }
        let mut path = vec![];
        let mut room = to;
        while room != from {
            let &(parent, step, gate) = prev.get(&room)?;
            path.push(step);
            if let Some(g) = gate {
                path.push(self.gates[&g]);
            }
            room = parent;
        }
        path.reverse();
        Some(path)
    }

    // Trace outward to the actor or a room, then open containers from outside in.
    fn access(&self, mem: &[u8], actor: u16, mut holder: u16) -> Option<Vec<usize>> {
        let mut open = vec![];
        let mut seen = BTreeSet::new();
        while holder != actor && !self.rooms.contains(&holder) {
            if holder == 0 || self.actors.contains_key(&holder) || !seen.insert(holder) {
                return None;
            }
            if let Some(&gate) = self.containers.get(&holder)
                && !holds(mem, gate)
            {
                open.push(*self.gates.get(&gate)?);
            }
            holder = objects::parent(mem, holder);
        }
        let mut path = if holder == actor {
            vec![]
        } else {
            self.route(mem, actor, objects::parent(mem, actor), holder)?
        };
        path.extend(open.into_iter().rev());
        Some(path)
    }

    fn task(&self, mem: &[u8], who: u16, item: u16, dest: u16) -> Option<Vec<Vec<usize>>> {
        if self.rooms.contains(&dest) && item == who {
            return Some(vec![self.route(
                mem,
                who,
                objects::parent(mem, who),
                dest,
            )?]);
        }
        let put = self.insert.get(&(item, dest));
        if dest != who && put.is_none() {
            return None;
        }
        let holder = objects::parent(mem, item);
        if holder != who {
            let pickup = self
                .take
                .get(&(who, item))?
                .iter()
                .find(|p| p.tests.iter().all(|&g| holds(mem, g)))?;
            if let Some(&(gate, target, cmd)) = self.reveal.get(&item)
                && !holds(mem, gate)
            {
                let mut path = self.access(mem, who, objects::parent(mem, target))?;
                path.push(cmd);
                return Some(vec![path]);
            }
            let mut path = self.access(mem, who, holder)?;
            path.push(pickup.command);
            return Some(vec![path]);
        }
        let path = self.access(mem, who, dest)?;
        Some(
            put?.iter()
                .map(|&cmd| {
                    let mut result = path.clone();
                    result.push(cmd);
                    result
                })
                .collect(),
        )
    }

    pub(crate) fn arrival(&self, fact: &Leaf) -> bool {
        matches!(fact, Leaf::Room(_))
            || matches!(fact, Leaf::Parent(item, dest) if self.actors.contains_key(item) && self.rooms.contains(dest))
    }

    pub(crate) fn routes(&self, mem: &[u8], fact: &Leaf, left: usize) -> Vec<Vec<usize>> {
        let destination = match fact {
            Leaf::Room(name) => self.names.get(name).copied(),
            Leaf::Global(0, goal::Compare::Eq, id) => Some(*id as u16),
            _ => None,
        };
        if let Some(to) = destination {
            if self.rooms.contains(&to)
                && let Some((&id, actor)) = self.actors.iter().find(|(_, a)| a.prefix.is_empty())
                && let Some(path) = self.route(mem, id, goal::global(mem, 0) as u16, to)
                && path.len() <= left
            {
                return vec![path.into_iter().map(|i| actor.commands[i]).collect()];
            }
            return vec![];
        }
        let Leaf::Parent(item, dest) = *fact else {
            return vec![];
        };
        let mut routes = vec![];
        for (&who, actor) in &self.actors {
            if let Some(paths) = self.task(mem, who, item, dest) {
                for path in paths.into_iter().filter(|p| p.len() <= left) {
                    routes.push(path.into_iter().map(|id| actor.commands[id]).collect())
                }
            }
        }
        routes
    }
}

fn pickup_tests(body: &[Value], site: &Value, bindings: [(u64, u16); 2]) -> Option<Vec<Gate>> {
    let mut tests = vec![];
    for (test, when) in guards(body, site) {
        let Some(&(_, id)) = bindings
            .iter()
            .find(|(var, _)| test["operands"][0]["variable"] == *var)
        else {
            continue;
        };
        if test["op"] == "test_attr"
            && let Some(bit @ 0..32) = literal(&test["operands"][1])
        {
            tests.push((id, bit as u8, when));
        }
        if test["op"] == "je"
            && let Some(values) = rows(&test["operands"])
                .iter()
                .skip(1)
                .map(literal)
                .collect::<Option<Vec<_>>>()
            && values.contains(&u64::from(id)) != when
        {
            return None;
        }
    }
    Some(tests)
}

fn holds(mem: &[u8], (id, bit, set): Gate) -> bool {
    objects::flag(mem, id, bit) == set
}

fn noun(code: &Code, id: u16) -> Option<String> {
    nouns(code.ir, id.into()).into_iter().next()
}

fn handler<'a>(code: &Code<'a>, row: &Value) -> Option<&'a [Value]> {
    code.bodies
        .get(&row["handler"]["address"].as_u64()?)
        .copied()
}

fn moves(body: &[Value], from: u64, to: u64) -> impl Iterator<Item = &Value> {
    body.iter().filter(move |s| {
        rows(&s["effects"]).iter().any(|e| {
            e["kind"] == "move" && e["object"]["variable"] == from && e["parent"]["variable"] == to
        })
    })
}

// A room may consume a direction for a specific actor before the movement handler.
pub(super) fn interception(code: &Code, exit: &Value) -> Option<u16> {
    let (stage, prop) = rows(&code.dispatcher["stages"]).iter().find_map(|stage| {
        let source = rows(&stage["sources"])
            .iter()
            .find(|s| s["phase"] == "room")?;
        Some((stage, source["property"].as_u64()?))
    })?;
    let body = code.property_handler(exit["object"].as_u64()?, prop)?;
    let ret = body.last()?;
    if ret["op"] != "rtrue" || body.iter().any(|i| i["op"] == "insert_obj") {
        return None;
    }
    let call = code
        .bodies
        .get(&code.dispatcher["routine"].as_u64()?)?
        .iter()
        .find(|i| i["pc"] == stage["pc"])?;
    let phase = literal(&call["call"]["arguments"][0])?;
    let reader = rows(&code.ir["exits"]["readers"])
        .iter()
        .find(|r| r["at"] == exit["reader"])?;
    let action = role(code.dispatcher, "action")?;
    let direct = role(code.dispatcher, "direct")?;
    let actor = role(code.dispatcher, "actor")?;
    let mut matches = BTreeMap::new();
    for (test, when) in guards(body, ret) {
        if !when || test["branch"]["to"] != "rfalse" || test["branch"]["when"] != false {
            return None;
        }
        let var = test["operands"][0]["variable"].as_u64()?;
        matches.insert(var, direct_binding(test, var)?);
    }
    let expected = *matches.get(&action)?;
    if matches.len() != 4
        || u64::from(*matches.get(&1)?) != phase
        || exit["direction"] != *matches.get(&direct)?
        || !rows(&code.ir["syntax"]["alternatives"])
            .iter()
            .any(|row| row["handler"]["address"] == reader["routine"] && row["action"] == expected)
    {
        return None;
    }
    matches.get(&actor).copied()
}

fn direct_binding(test: &Value, direct: u64) -> Option<u16> {
    let [role, value] = rows(&test["operands"]) else {
        return None;
    };
    (test["op"] == "je" && role["variable"] == direct).then_some(())?;
    u16::try_from(literal(value)?).ok()
}

impl World {
    fn actor_edges(&self, output: &mut Vec<Value>) {
        for (&actor, a) in &self.actors {
            if a.prefix.is_empty() {
                continue;
            }
            for (from, exits) in &self.exits {
                for edge in exits {
                    if edge.intercepted == Some(actor) {
                        continue;
                    }
                    let mut requires = vec![format!("in=#{actor}:#{from}")];
                    if let Some((id, bit, set)) = edge.gate {
                        requires.push(super::flag(id.into(), bit.into(), set));
                    }
                    output.push(serde_json::json!({"kind":"actor-exit","requires":requires,
                        "effects":[format!("in=#{actor}:#{}",edge.to)]}));
                }
            }
        }
    }

    pub(super) fn transfers(&mut self, code: &Code, vm: &Vm, output: &mut Vec<Value>) {
        let targets = (1..=vm.game.objects()).map(|item| (item, 0)).collect();
        self.bind(code, vm, &targets);
        self.actor_edges(output);
        let mem = vm.memory();
        let mut items = BTreeMap::<u16, BTreeSet<u16>>::new();
        let mut keys: Vec<_> = self.take.keys().copied().collect();
        keys.sort_unstable();
        for (actor, item) in keys {
            if item == actor || self.rooms.contains(&item) {
                continue;
            }
            let Some(pickup) = self.take[&(actor, item)]
                .iter()
                .find(|p| p.tests.iter().all(|&g| holds(mem, g)))
            else {
                continue;
            };
            let mut requires: Vec<_> = pickup
                .tests
                .iter()
                .map(|&(id, bit, set)| super::flag(id.into(), bit.into(), set))
                .collect();
            let mut seen = BTreeSet::new();
            let mut parent = objects::parent(mem, item);
            while parent != 0 && seen.insert(parent) {
                if let Some(&(id, bit, set)) = self.containers.get(&parent) {
                    requires.push(super::flag(id.into(), bit.into(), set));
                }
                if self.rooms.contains(&parent) {
                    requires.push(if self.actors[&actor].prefix.is_empty() {
                        format!("global:0={parent}")
                    } else {
                        format!("within=#{actor}:#{parent}")
                    });
                    break;
                }
                parent = objects::parent(mem, parent);
            }
            output.push(serde_json::json!({"kind":"pickup","requires":requires,"effects":[format!("in=#{item}:#{actor}")]}));
            items.entry(actor).or_default().insert(item);
        }
        if !self.can_insert {
            return;
        }
        let mut destinations = BTreeMap::new();
        for (&dest, &(_, bit, set)) in &self.containers {
            if noun(code, dest).is_some() {
                destinations.insert(dest, super::flag(dest.into(), bit.into(), set));
                let mut writers = vec![];
                let parent = objects::parent(mem, dest);
                if self.rooms.contains(&parent) {
                    code.attribute(
                        dest.into(),
                        bit.into(),
                        set,
                        &format!("global:0={parent}"),
                        &mut writers,
                    );
                    output.extend(writers.iter().map(|rule| serde_json::json!(rule)));
                }
            }
        }
        for (actor, cargo) in items {
            output.push(serde_json::json!({"transfer":{"actor":actor,"items":cargo,"destinations":destinations}}));
        }
    }
}

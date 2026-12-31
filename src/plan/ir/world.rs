//! Actor-specific movement and access through the live containment tree.
use super::{
    Code, Leaf, Rule, Vm, aliases, container_gate, goal, guards, literal, nouns, objects, role,
    rows,
};
mod boarding;
mod controls;
mod elevation;
mod interlock;
mod joint;
mod navigation;
mod orders;
mod recovery;
mod transport;
use anyhow::Result;
pub(crate) use navigation::{Crossings, Step};
pub(crate) use recovery::Barrier;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

type Gate = (u16, u8, bool);
struct Pickup {
    command: usize,
    tests: Vec<Gate>,
}

// Count a chain of child/sibling reads whose final nonzero branch shares
// a rejection with a required possession test.
fn capacity(body: &[Value], site: &Value, actor: u64) -> Option<usize> {
    let mut lengths = HashMap::new();
    for ins in body {
        let n = match ins["op"].as_str() {
            Some("get_child") if ins["operands"][0]["variable"] == actor => 1,
            Some("get_sibling") => {
                let [o] = rows(&ins["origins"][0]) else {
                    continue;
                };
                let Some(n) = o["result"].as_u64().and_then(|pc| lengths.get(&pc)) else {
                    continue;
                };
                n + 1
            }
            _ => continue,
        };
        lengths.insert(ins["pc"].as_u64()?, n);
        if n > 1
            && ins["branch"]["when"] == true
            && ins["branch"]["to"].is_u64()
            && guards(body, site).any(|(g, w)| {
                w && g["op"] == "jin"
                    && g["operands"][1]["variable"] == actor
                    && g["branch"]["when"] == false
                    && g["branch"]["to"] == ins["branch"]["to"]
            })
        {
            return Some(n - 1);
        }
    }
    None
}

fn release_verb<'a>(code: &Code<'a>, actor: u64, direct: u64) -> Option<&'a str> {
    for row in code.unary() {
        let flags = rows(&row["slots"][0]["search_flags"]);
        if !flags.iter().any(|s| s == "HELD") || !flags.iter().any(|s| s == "HAVE") {
            continue;
        }
        let Some(handler) = row["handler"]["address"]
            .as_u64()
            .and_then(|id| code.bodies.get(&id))
        else {
            continue;
        };
        let callees = handler.iter().filter_map(|call| {
            let [target] = rows(&call["call"]["targets"]) else {
                return None;
            };
            code.bodies.get(&target.as_u64()?).copied()
        });
        for body in std::iter::once(*handler).chain(callees) {
            if body.iter().any(|s|s["op"]=="insert_obj" && s["operands"][0]["variable"]==direct &&
                matches!(rows(&s["origins"][1]),[origin] if body.iter().any(|r|r["op"]=="get_parent" &&
                    r["operands"][0]["variable"]==actor && r["pc"]==origin["result"]))){
                return aliases(row).next();
            }
        }
    }
    None
}

struct Return {
    from: u16,
    to: u16,
    rule: usize,
    held: Vec<u16>,
    capacity: Option<usize>,
}

#[derive(Default)]
struct Edge {
    vehicle: Option<u16>,
    to: u16,
    direction: usize,
    gate: Option<Gate>,
    intercepted: Option<u16>,
    capacity: Option<usize>,
    checks: Vec<(Leaf, Option<usize>)>,
}

#[derive(Default)]
pub(super) struct Actor {
    prefix: String,
    commands: Vec<usize>,
}

pub(crate) struct Scope {
    pub(crate) actor: u16,
    pub(crate) room: u16,
    pub(crate) prefix: String,
    pub(crate) objects: Vec<u16>,
}

#[derive(Default)]
pub(crate) struct World {
    controls: Option<controls::Controls>,
    elevation: BTreeMap<u16, elevation::Access>,
    orders: orders::Orders,
    interlock: Option<interlock::Interlock>,
    joint: BTreeMap<u16, joint::Reveal>,
    transport: transport::Transport,
    currents: BTreeMap<u16, u8>,
    boarding: BTreeMap<u16, boarding::Boarding>,
    access_writers: BTreeMap<(u16, u8), Vec<recovery::Writer>>,
    navigation: Option<std::cell::RefCell<navigation::Navigator>>,
    pub(super) rooms: BTreeSet<u16>,
    exits: BTreeMap<u16, Vec<Edge>>,
    outcomes: BTreeSet<(u16, usize)>,
    returns: Vec<Return>,
    release: BTreeMap<u16, usize>,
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
            vehicle: None,
            to,
            direction,
            gate,
            intercepted,
            capacity: None,
            checks: vec![],
        });
    }

    // A room handler initializes an exit gate and can close it only while
    // inspecting a carried item. Empty inventory suffices even if the last
    // command left the global stale.
    fn inventory_gate(code: &Code, room: u64, exit: &Value) -> Option<usize> {
        let actor = role(code.dispatcher, "actor")?;
        let property = code.room_property()?;
        let body = code.property_handler(room, property)?;
        let gate = exit["global"].as_u64()?;
        let mut writes = body
            .iter()
            .filter(|s| s["op"] == "store" && literal(&s["operands"][0]) == Some(gate));
        let open = writes.next()?;
        let close = writes.next()?;
        if writes.next().is_some()
            || literal(&open["operands"][1])? == 0
            || literal(&close["operands"][1])? != 0
            || !rows(&close["guards"]).starts_with(rows(&open["guards"]))
        {
            return None;
        }
        guards(body, close)
            .any(|(check, when)| {
                !when
                    && check["op"] == "jz"
                    && rows(&check["origins"][0]).iter().any(|src| {
                        body.iter().any(|read| {
                            read["op"] == "get_child"
                                && read["pc"] == src["result"]
                                && read["operands"][0]["variable"] == actor
                        })
                    })
            })
            .then_some(0)
    }

    pub(super) fn record_global(&mut self, code: &Code, exit: &Value, rule: usize) {
        if let Some(from @ 1..=255) = exit["object"].as_u64()
            && let Some(to @ 1..=255) = exit["to"].as_u64()
            && interception(code, exit).is_none()
        {
            self.returns.push(Return {
                from: from as u16,
                to: to as u16,
                rule,
                held: vec![],
                capacity: Self::inventory_gate(code, from, exit),
            });
        }
    }

    // A positive containment test on the actor implies a successful get_child.
    // Omit exits with guards that cannot be checked on the route.
    pub(super) fn record_return(
        &mut self,
        code: &Code,
        exit: &Value,
        body: &[Value],
        site: &Value,
        rule: usize,
        mut known: usize,
    ) {
        let Some(actor) = role(code.dispatcher, "actor") else {
            return;
        };
        let mut held = vec![];
        let mut has_child = 0;
        for (test, when) in guards(body, site) {
            if !when {
                continue;
            }
            let args = &test["operands"];
            if test["op"] == "jin"
                && args[1]["variable"] == actor
                && let Some(id @ 1..=255) = literal(&args[0])
            {
                held.push(id as u16);
            } else if test["op"] == "get_child" && args[0]["variable"] == actor {
                has_child += 1;
            }
        }
        if !held.is_empty() {
            known += held.len() + has_child;
        }
        if known == rows(&site["guards"]).len()
            && let Some(from @ 1..=255) = exit["object"].as_u64()
            && let Some(to @ 1..=255) = literal(&site["operands"][0])
            && interception(code, exit).is_none()
        {
            self.returns.push(Return {
                from: from as u16,
                to: to as u16,
                rule,
                held,
                capacity: capacity(body, site, actor),
            });
        }
    }

    pub(super) fn bind_returns(
        &mut self,
        code: &Code,
        vm: &Vm,
        exits: &mut [Rule],
        actions: &[Rule],
    ) -> Result<()> {
        let Some(actor) = role(code.dispatcher, "actor") else {
            return Ok(());
        };
        let who = goal::global(vm.memory(), (actor - 16) as u8) as u16;
        if !(1..=vm.game.objects()).contains(&who) {
            return Ok(());
        }
        let atom = |s: &str| -> Result<Leaf> {
            let goal::Test::Leaf(leaf, _) = goal::Test::atom(s, vm.game.story(), vm)? else {
                unreachable!()
            };
            Ok(leaf)
        };
        for Return {
            from,
            to,
            rule,
            held,
            capacity,
        } in std::mem::take(&mut self.returns)
        {
            let rule = &mut exits[rule];
            rule.requires
                .extend(held.into_iter().map(|id| format!("in=#{id}:#{who}")));
            let scope = format!("global:0={from}");
            let mut checks = vec![];
            for s in &rule.requires {
                let leaf = atom(s)?;
                let mut setup = None;
                if let Leaf::Global(slot, op, n) = leaf
                    && slot != 0
                {
                    // Only a local writer whose other guards follow from the
                    // missing test can be inserted as a single route step.
                    for action in actions {
                        if !action.requires.contains(&scope) {
                            continue;
                        }
                        let mut valid = true;
                        for g in action.requires.iter().filter(|g| **g != scope) {
                            valid &= matches!(atom(g)?,Leaf::Global(k,goal::Compare::Eq,v)
                                if k == slot && op == goal::Compare::Ne && v == n);
                        }
                        if valid && action.effects.iter().any(|e| matches!(atom(e),Ok(Leaf::Global(k,goal::Compare::Eq,v)) if k == slot && op.holds(v,n))) {
                            setup = Some(self.word(action.command.clone()));
                            break;
                        }
                    }
                }
                checks.push((leaf, setup));
            }
            self.rooms.extend([from, to]);
            let direction = self.word(rule.command.clone());
            self.exits.entry(from).or_default().push(Edge {
                vehicle: None,
                to,
                direction,
                gate: None,
                intercepted: None,
                checks,
                capacity,
            });
        }
        Ok(())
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
        self.compile_joint(intern)?;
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
                if self.location(mem, id).is_none() {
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
        for edge in self.exits.values().flatten() {
            for (leaf, _) in &edge.checks {
                if let Leaf::Flag(id, bit, set) = *leaf {
                    gates.insert((id, bit, set));
                }
            }
        }
        let release = release_verb(code, actor, direct);
        let mut items: BTreeSet<_> = targets.iter().map(|&(item, _)| item).collect();
        if release.is_some() {
            items.extend(
                (1..=vm.game.objects())
                    .filter(|&item| self.actors.contains_key(&objects::parent(mem, item))),
            );
        }
        if !items.is_empty() {
            self.inventory(code, vm, targets, &items, (actor, direct), None);
        }
        if let Some(verb) = release {
            for item in items {
                if self
                    .actors
                    .keys()
                    .any(|&who| self.take.contains_key(&(who, item)))
                    && let Some(noun) = noun(code, item)
                {
                    let cmd = self.word(format!("{verb} {noun}"));
                    self.release.insert(item, cmd);
                }
            }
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
        items: &BTreeSet<u16>,
        (actor, direct): (u64, u64),
        syntax: Option<&crate::parser::Syntax>,
    ) {
        let name = |item| {
            syntax
                .and_then(|s| s.distinct(item))
                .or_else(|| noun(code, item))
        };
        let mem = vm.memory();
        let mut container = None;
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
                    for &item in items {
                        let Some(n) = name(item) else { continue };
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
        self.placements(code, targets, direct, name, false);
    }

    fn placements(
        &mut self,
        code: &Code,
        targets: &BTreeSet<(u16, u16)>,
        direct: u64,
        name: impl Fn(u16) -> Option<String>,
        recipients: bool,
    ) {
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
                    if self.actors.contains_key(&dest) != recipients || self.rooms.contains(&dest) {
                        continue;
                    }
                    let (Some(a), Some(b)) = (name(item), name(dest)) else {
                        continue;
                    };
                    let cmd = self.word(format!("{verb} {a} {prep} {b}"));
                    self.insert.entry((item, dest)).or_default().push(cmd);
                }
            }
        }
    }

    pub(crate) fn actor(&self, id: u16) -> bool {
        self.actors.contains_key(&id)
    }

    pub(crate) fn entered_unladen(&self, vm: &Vm, before: &crate::vm::State) -> bool {
        let room = goal::global(vm.memory(), 0) as u16;
        let at = objects::globals(vm.memory()) as u32;
        before
            .snapshot()
            .word(&vm.game.program, at)
            .is_some_and(|from| {
                from != room
                    && self.exits.get(&from).is_some_and(|edges| {
                        edges.iter().any(|e| e.to == room && e.capacity == Some(0))
                    })
            })
    }

    // A room callback can jump directly from an action comparison to an
    // observed outcome without changing any persistent world predicate.
    pub(super) fn bind_outcomes(&mut self, code: &Code, winning: &BTreeSet<usize>) {
        let Some(action) = role(code.dispatcher, "action").filter(|_| !winning.is_empty()) else {
            return;
        };
        let Some(prop) = code.room_property() else {
            return;
        };
        let verbs = rows(&code.ir["syntax"]["alternatives"])
            .iter()
            .filter(|r| r["arity"] == 0)
            .filter_map(|r| Some((r["action"].as_u64()?, aliases(r).next()?)))
            .collect::<BTreeMap<_, _>>();
        for id in code.exit_rooms() {
            let Ok(room) = u16::try_from(id) else {
                continue;
            };
            let Some(body) = code.property_handler(id, prop) else {
                continue;
            };
            for test in body.iter().filter(|s| {
                s["op"] == "je"
                    && s["operands"][0]["variable"] == action
                    && s["branch"]["when"] == true
                    && s["branch"]["to"]
                        .as_u64()
                        .is_some_and(|at| winning.contains(&(at as usize)))
            }) {
                for verb in rows(&test["operands"])
                    .iter()
                    .skip(1)
                    .filter_map(literal)
                    .filter_map(|a| verbs.get(&a))
                {
                    let command = self.word((*verb).to_owned());
                    self.outcomes.insert((room, command));
                }
            }
        }
    }

    pub(crate) fn outcomes(&self, mem: &[u8], left: usize) -> Vec<usize> {
        let Some(actor) = self.primary() else {
            return vec![];
        };
        let from = goal::global(mem, 0) as u16;
        self.outcomes
            .iter()
            .filter_map(|&(room, command)| {
                let first = if room == from {
                    command
                } else {
                    let path = self.route(mem, actor, from, room, 0)?;
                    if path.len() >= left {
                        return None;
                    }
                    *path.first()?
                };
                Some(self.actors[&actor].commands[first])
            })
            .collect()
    }

    pub(crate) fn primary(&self) -> Option<u16> {
        self.actors
            .iter()
            .find_map(|(&id, actor)| actor.prefix.is_empty().then_some(id))
    }

    pub(crate) fn interaction_scopes(&self, mem: &[u8], count: u16) -> Vec<Scope> {
        let mut first = vec![0; usize::from(count) + 1];
        let mut next = vec![0; first.len()];
        for item in (1..=count).rev() {
            let holder = objects::parent(mem, item);
            if holder != 0 && holder <= count && !self.rooms.contains(&item) {
                next[usize::from(item)] = std::mem::replace(&mut first[usize::from(holder)], item);
            }
        }
        let mut pending = Vec::new();
        let mut scopes = Vec::new();
        for (&actor, person) in &self.actors {
            if actor == 0 || actor > count {
                continue;
            }
            let Some(room) = self.actor_room(mem, actor) else {
                continue;
            };
            if room > count || !self.rooms.contains(&room) {
                continue;
            }
            let mut objects = Vec::new();
            pending.extend([actor, room]);
            while let Some(holder) = pending.pop() {
                let mut item = first[usize::from(holder)];
                while item != 0 {
                    if item != actor {
                        objects.push(item);
                        if !self.actors.contains_key(&item)
                            && self
                                .containers
                                .get(&item)
                                .is_none_or(|&gate| holds(mem, gate))
                        {
                            pending.push(item);
                        }
                    }
                    item = next[usize::from(item)];
                }
            }
            objects.sort_unstable();
            scopes.push(Scope {
                actor,
                room,
                prefix: person.prefix.clone(),
                objects,
            });
        }
        scopes
    }

    fn pickup(&self, mem: &[u8], who: u16, item: u16) -> Option<usize> {
        self.take
            .get(&(who, item))?
            .iter()
            .find(|p| p.tests.iter().all(|&g| holds(mem, g)))
            .map(|p| p.command)
    }

    pub(crate) fn missed_pickup(&self, mem: &[u8], command: usize) -> Option<(usize, u16)> {
        let who = self.primary()?;
        let commands = &self.actors[&who].commands;
        self.take
            .keys()
            .any(|&(actor, item)| {
                actor == who
                    && objects::parent(mem, item) != who
                    && self
                        .pickup(mem, who, item)
                        .is_some_and(|id| commands[id] == command)
            })
            .then_some((command, who))
    }

    // Releasing a carried container changes the load by one. Its descendants
    // stay inside it. Require a pickup binding to support retrieval.
    fn droppable(&self, mem: &[u8], who: u16, item: u16) -> bool {
        objects::parent(mem, item) == who && self.pickup(mem, who, item).is_some()
    }

    pub(crate) fn releases(&self, mem: &[u8], who: u16) -> Vec<(u16, usize)> {
        let Some(actor) = self.actors.get(&who) else {
            return vec![];
        };
        if self.location(mem, who).is_none() {
            return vec![];
        }
        self.release
            .iter()
            .filter(|&(&item, _)| self.droppable(mem, who, item))
            .map(|(&item, &cmd)| (item, actor.commands[cmd]))
            .collect()
    }

    // An actor can occupy a seat inside a vehicle. Only room ancestors
    // participate in the exit graph.
    fn location(&self, mem: &[u8], actor: u16) -> Option<(u16, BTreeSet<u16>)> {
        let mut holder = objects::parent(mem, actor);
        let mut aboard = BTreeSet::new();
        while !self.rooms.contains(&holder) {
            if holder == 0
                || holder == actor
                || self.actors.contains_key(&holder)
                || !aboard.insert(holder)
            {
                return None;
            }
            holder = objects::parent(mem, holder);
        }
        Some((holder, aboard))
    }

    // Only containers below the common ancestor need opening.
    fn access(&self, mem: &[u8], actor: u16, mut holder: u16, cargo: u16) -> Option<Vec<usize>> {
        let location = self.location(mem, actor);
        let mut open = vec![];
        let mut seen = BTreeSet::new();
        let mut path = loop {
            if holder == actor
                || location
                    .as_ref()
                    .is_some_and(|(_, aboard)| aboard.contains(&holder))
            {
                break vec![];
            }
            if self.rooms.contains(&holder) {
                break self.route(mem, actor, location?.0, holder, cargo)?;
            }
            if holder == 0 || self.actors.contains_key(&holder) || !seen.insert(holder) {
                return None;
            }
            if let Some(&gate) = self.containers.get(&holder)
                && !holds(mem, gate)
            {
                open.push(*self.gates.get(&gate)?);
            }
            holder = objects::parent(mem, holder);
        };
        path.extend(open.into_iter().rev());
        Some(path)
    }

    fn task(&self, mem: &[u8], who: u16, item: u16, dest: u16) -> Option<Vec<Vec<usize>>> {
        if self.rooms.contains(&dest) {
            let (from, aboard) = self.location(mem, who)?;
            if item != who && !(aboard.contains(&item) && objects::parent(mem, item) == from) {
                return None;
            }
            return Some(vec![self.route(mem, who, from, dest, 0)?]);
        }
        if who == item && self.primary() == Some(who) && self.boarding.contains_key(&dest) {
            return Some(vec![self.embark(mem, who, dest)?]);
        }
        let put = self.insert.get(&(item, dest));
        if dest != who && put.is_none() {
            return None;
        }
        let holder = objects::parent(mem, item);
        if dest != who && self.actors.contains_key(&dest) && holder != who {
            return None;
        }
        if holder != who {
            let pickup = self.pickup(mem, who, item)?;
            if let Some(&(gate, target, cmd)) = self.reveal.get(&item)
                && !holds(mem, gate)
            {
                let mut path = self.access(mem, who, objects::parent(mem, target), 0)?;
                path.push(cmd);
                return Some(vec![path]);
            }
            let mut path = self.access(mem, who, holder, 0)?;
            path.push(pickup);
            return Some(vec![path]);
        }
        if dest == who {
            return None;
        }
        let to = if self.actors.contains_key(&dest) {
            self.location(mem, dest)?.0
        } else {
            dest
        };
        let path = self.access(mem, who, to, item)?;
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
        if let Leaf::Room(name) = fact
            && left > 0
            && let Some(word) = self.departure(mem, name)
        {
            return vec![vec![word]];
        }
        if let Some(devices) = self.transport.devices.get(fact) {
            return self.enable_crossing(mem, devices, left);
        }
        let destination = match fact {
            Leaf::Room(name) => self.names.get(name).copied(),
            Leaf::Here(id) => Some(objects::parent(mem, *id)),
            Leaf::Global(0, goal::Compare::Eq, id) => Some(*id as u16),
            _ => None,
        };
        if let Some(to) = destination {
            if self.rooms.contains(&to)
                && let Some(id) = self.primary()
                && let Some(path) = self.route(mem, id, goal::global(mem, 0) as u16, to, 0)
                && path.len() <= left
            {
                return vec![
                    path.into_iter()
                        .map(|i| self.actors[&id].commands[i])
                        .collect(),
                ];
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

#[cfg(test)]
mod load_tests {
    use super::*;
    use serde_json::json;

    fn place(mem: &mut [u8], id: u16, parent: u8) {
        let table = usize::from(objects::word(mem, 10));
        mem[table + 62 + 9 * usize::from(id - 1) + 4] = parent;
    }

    #[test]
    fn scope_follows_live_container_gates_and_owns_only_one_inventory() {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[17] = 5;
        for (item, holder) in [
            (1, 5),
            (2, 5),
            (3, 1),
            (4, 2),
            (6, 3),
            (7, 6),
            (8, 5),
            (9, 8),
            (10, 11),
            (11, 10),
        ] {
            place(&mut mem, item, holder);
        }
        let mut world = World::default();
        world.rooms.extend([5, 12]);
        world.actors.insert(1, Actor::default());
        world.actors.insert(
            2,
            Actor {
                prefix: "ada, ".into(),
                ..Actor::default()
            },
        );
        for id in [3, 6, 8] {
            world.containers.insert(id, (id, 1, true));
        }
        mem[objects::flag_byte(&mem, 3, 1)] = 64;
        let scopes = world.interaction_scopes(&mem, 12);
        assert_eq!(scopes[0].objects, [2, 3, 6, 8]);
        assert_eq!(scopes[1].objects, [1, 4, 8]);
        assert_eq!(scopes[1].prefix, "ada, ");
        mem[objects::flag_byte(&mem, 6, 1)] = 64;
        mem[objects::flag_byte(&mem, 8, 1)] = 64;
        place(&mut mem, 2, 12);
        let scopes = world.interaction_scopes(&mem, 12);
        assert_eq!(scopes[0].objects, [3, 6, 7, 8, 9]);
        assert_eq!((scopes[1].actor, scopes[1].room), (2, 12));
        assert_eq!(scopes[1].objects, [4]);
        place(&mut mem, 2, 10);
        assert_eq!(world.interaction_scopes(&mem, 12).len(), 1);
    }

    #[test]
    fn local_exits_bind_each_direction_once_per_live_actor() -> Result<()> {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 16;
        mem[17] = 5;
        place(&mut mem, 2, 3);
        place(&mut mem, 3, 6);
        let mut world = World::default();
        world.edge(5, 6, "east", None, None);
        world.edge(5, 7, "east", None, None);
        world.edge(5, 7, "north", Some((4, 0, true)), None);
        world.edge(6, 5, "west", None, None);
        world.actors.insert(1, Actor::default());
        world.actors.insert(
            2,
            Actor {
                prefix: "ada, ".into(),
                ..Actor::default()
            },
        );
        let mut words = vec![];
        world.compile(&mut |s| {
            words.push(s);
            Ok(words.len() - 1)
        })?;
        let exits = |mem: &[u8]| {
            world
                .local_exits(mem)
                .into_iter()
                .map(|(id, step)| (step.actor(), step.origin_room(), words[id].as_str()))
                .collect::<Vec<_>>()
        };
        assert_eq!(exits(&mem), [(1, 5, "east"), (2, 6, "ada, west")]);
        place(&mut mem, 3, 5);
        assert_eq!(exits(&mem), [(1, 5, "east"), (2, 5, "ada, east")]);
        place(&mut mem, 3, 0);
        assert_eq!(exits(&mem), [(1, 5, "east")]);
        mem[objects::flag_byte(&mem, 4, 0)] = 128;
        assert!(exits(&mem).contains(&(1, 5, "north")));
        Ok(())
    }

    #[test]
    fn refused_acquisition_routes_helper_then_tracks_recipient() -> Result<()> {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        for (child, parent) in [(1, 6), (2, 5), (8, 6)] {
            place(&mut mem, child, parent);
        }
        let mut world = World::default();
        world.edge(5, 6, "east", None, None);
        world.edge(6, 7, "south", None, None);
        let command = world.word("take spool".into());
        for (who, prefix) in [(1, "ada, "), (2, "bo, ")] {
            world.actors.insert(
                who,
                Actor {
                    prefix: prefix.into(),
                    ..Actor::default()
                },
            );
            world.take.insert(
                (who, 8),
                vec![Pickup {
                    command,
                    tests: vec![],
                }],
            );
        }
        let give = world.word("put spool in ada".into());
        world.insert.insert((8, 1), vec![give]);
        let mut words = vec![];
        world.compile(&mut |s| {
            words.push(s);
            Ok(words.len() - 1)
        })?;
        let goal = Leaf::Parent(8, 1);
        let request = [crate::parser::Intent {
            actor: Some(1),
            action: 3,
            direct: 8,
            indirect: 0,
        }];
        let id = world.routes(&mem, &goal, 1)[0][0];
        let helpers = world.assistants(&mem, id, &request);
        assert_eq!(helpers, BTreeSet::from([Leaf::Parent(8, 2)]));
        assert!(
            world
                .assistants(&mem, world.actors[&2].commands[command], &request)
                .is_empty()
        );
        let route = |mem: &[u8], fact: &Leaf, bound| {
            world
                .routes(mem, fact, bound)
                .into_iter()
                .flatten()
                .map(|i| words[i].as_str())
                .collect::<Vec<_>>()
        };
        let help = helpers.first().unwrap();
        assert_eq!(route(&mem, help, 2), ["bo, east", "bo, take spool"]);
        place(&mut mem, 2, 6);
        place(&mut mem, 8, 2);
        assert_eq!(route(&mem, &goal, 1), ["bo, put spool in ada"]);
        place(&mut mem, 1, 7);
        assert!(route(&mem, &goal, 1).is_empty());
        assert_eq!(route(&mem, &goal, 2), ["bo, south", "bo, put spool in ada"]);
        place(&mut mem, 8, 1);
        assert!(route(&mem, &goal, 2).is_empty());
        Ok(())
    }

    #[test]
    fn nested_actor_replans_from_the_live_vehicle_room() -> Result<()> {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        mem[13] = 32;
        mem[33] = 6;
        for (child, parent) in [(1, 6), (2, 3), (3, 4), (4, 5), (8, 7)] {
            place(&mut mem, child, parent);
        }
        let mut world = World::default();
        world.actors.insert(1, Actor::default());
        world.actors.insert(
            2,
            Actor {
                prefix: "ada, ".into(),
                ..Default::default()
            },
        );
        world.edge(5, 6, "east", None, None);
        world.edge(6, 7, "down", None, None);
        let command = world.word("take buoy".into());
        world.take.insert(
            (2, 8),
            vec![Pickup {
                command,
                tests: vec![],
            }],
        );
        world.containers.insert(4, (4, 1, true));
        let mut words = vec![];
        world.compile(&mut |s| {
            words.push(s);
            Ok(words.len() - 1)
        })?;
        let path = |mem: &[u8], fact: Leaf, left| {
            world
                .routes(mem, &fact, left)
                .into_iter()
                .flatten()
                .map(|id| words[id].as_str())
                .collect::<Vec<_>>()
        };
        let take = Leaf::Parent(8, 2);
        assert!(path(&mem, take.clone(), 2).is_empty());
        assert_eq!(
            path(&mem, take.clone(), 3),
            ["ada, east", "ada, down", "ada, take buoy"]
        );
        assert_eq!(
            path(&mem, Leaf::Parent(4, 7), 2),
            ["ada, east", "ada, down"]
        );
        assert!(path(&mem, Leaf::Parent(3, 7), 2).is_empty());
        place(&mut mem, 4, 6);
        assert_eq!(path(&mem, take.clone(), 2), ["ada, down", "ada, take buoy"]);
        place(&mut mem, 4, 7);
        assert_eq!(path(&mem, take.clone(), 1), ["ada, take buoy"]);
        place(&mut mem, 8, 4);
        assert_eq!(path(&mem, take.clone(), 1), ["ada, take buoy"]);
        place(&mut mem, 2, 6);
        assert!(path(&mem, take, 2).is_empty());
        place(&mut mem, 4, 5);
        assert!(path(&mem, Leaf::Parent(4, 7), 2).is_empty());
        Ok(())
    }

    #[test]
    fn releases_only_direct_recoverable_items_aboard_vehicle() -> Result<()> {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        for (child, parent) in [(2, 3), (3, 4), (4, 5), (6, 2), (7, 6), (8, 2), (9, 2)] {
            place(&mut mem, child, parent);
        }
        let mut world = World::default();
        world.rooms.insert(5);
        world.actors.insert(
            2,
            Actor {
                prefix: "ada, ".into(),
                ..Default::default()
            },
        );
        assert_eq!(world.primary(), None);
        for item in [9, 8, 7, 6] {
            let cmd = world.word(format!("release {item}"));
            world.release.insert(item, cmd);
            let command = world.word(format!("take {item}"));
            let tests = if item == 8 {
                vec![(8, 0, true)]
            } else {
                vec![]
            };
            world
                .take
                .insert((2, item), vec![Pickup { command, tests }]);
        }
        let mut words = vec![];
        world.compile(&mut |word| {
            words.push(word);
            Ok(words.len() - 1)
        })?;
        let releases = world.releases(&mem, 2);
        assert_eq!(
            releases
                .iter()
                .map(|&(id, cmd)| (id, words[cmd].as_str()))
                .collect::<Vec<_>>(),
            [(6, "ada, release 6"), (9, "ada, release 9")]
        );
        assert!(world.releases(&mem, 1).is_empty());
        place(&mut mem, 6, 3);
        assert_eq!(world.releases(&mem, 2), [releases[1]]);
        let path = world.routes(&mem, &Leaf::Parent(6, 2), 1);
        assert_eq!(words[path[0][0]], "ada, take 6");
        place(&mut mem, 3, 2);
        assert!(world.releases(&mem, 2).is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn bind_drop_and_retrieve_without_a_capacity_exit() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let mut vm = goal::boot(&story, 1)?;
        let prefix = ["n", "e", "open window", "w", "w", "take sword"].map(String::from);
        crate::begin(&mut vm, &prefix)?;
        let who = objects::resolve("cretin", &vm)?;
        let sword = objects::resolve("sword", &vm)?;
        let lamp = objects::resolve("brass lantern", &vm)?;
        let actor = (16..=255u8)
            .find(|&v| goal::global(vm.memory(), v - 16) as u16 == who)
            .unwrap();
        let ir = json!({
            "objects":[{"id":sword,"properties":[{"data":[0,1]}]},{"id":lamp,"properties":[{"data":[0,2]}]}],
            "dictionary":[{"address":1,"text":"sword"},{"address":2,"text":"lamp"}],
            "syntax":{"alternatives":[
                {"arity":1,"handler":{"address":1},"aliases":[{"text":"drop"}],"slots":[{"search_flags":["HELD","HAVE"]}]},
                {"arity":1,"handler":{"address":2},"aliases":[{"text":"get"}],"slots":[{}]}]},
            "drop":[{"op":"get_parent","pc":10,"operands":[{"variable":actor}]},
                {"op":"insert_obj","operands":[{"variable":60},{}],"origins":[[],[{"result":10}]]}],
            "get":[{"effects":[{"kind":"move","object":{"variable":60},"parent":{"variable":actor}}]}]
        });
        let dispatcher = json!({"actor":[actor],"direct":[60]});
        let code = Code {
            ir: &ir,
            dispatcher: &dispatcher,
            bodies: HashMap::from([(1, rows(&ir["drop"])), (2, rows(&ir["get"]))]),
        };
        let mut world = World::default();
        world.bind(&code, &vm, &BTreeSet::from([(lamp, who)]));
        assert_eq!(world.primary(), Some(who));
        let mut words = vec![];
        world.compile(&mut |s| {
            words.push(s);
            Ok(words.len() - 1)
        })?;
        let drop = world.releases(vm.memory(), who);
        assert_eq!(drop.len(), 1);
        assert_eq!(drop[0].0, sword);
        vm.line(&words[drop[0].1])?;
        vm.run(&BTreeSet::new())?;
        assert!(world.releases(vm.memory(), who).is_empty());
        let path = world.routes(vm.memory(), &Leaf::Parent(sword, who), 1);
        let take = path[0][0];
        assert_eq!(world.missed_pickup(vm.memory(), take), Some((take, who)));
        vm.line(&words[take])?;
        vm.run(&BTreeSet::new())?;
        assert_eq!(objects::parent(vm.memory(), sword), who);
        assert_eq!(world.missed_pickup(vm.memory(), take), None);
        vm.line("get lamp")?;
        vm.run(&BTreeSet::new())?;
        assert_eq!(world.releases(vm.memory(), who).len(), 2);
        Ok(())
    }

    #[test]
    fn actor_location_rejects_cycles_other_actors_and_detached_holders() {
        let mut mem = [0; 256];
        mem[0] = 3;
        mem[11] = 64;
        let mut world = World::default();
        world.actors.insert(1, Actor::default());
        world.rooms.insert(5);
        place(&mut mem, 1, 5);
        place(&mut mem, 2, 3);
        place(&mut mem, 3, 4);
        for parent in [0, 1, 2, 3] {
            place(&mut mem, 4, parent);
            assert!(world.location(&mem, 2).is_none());
            assert!(world.access(&mem, 2, 5, 0).is_none());
        }
    }

    #[test]
    fn sibling_limit_and_release_require_matching_origins() {
        let ir = json!({"syntax":{"alternatives":[{"arity":1,"handler":{"address":1},"aliases":[{"text":"release"}],"slots":[{"search_flags":["HELD","HAVE"]}]}]},
            "handler":[{"call":{"targets":[2]}}],
            "release":[{"op":"get_parent","pc":10,"operands":[{"variable":42}]},{"op":"insert_obj","operands":[{"variable":60},{}],"origins":[[],[{"result":10}]]}],
            "exit":[{"op":"get_child","pc":1,"operands":[{"variable":42}]},
              {"op":"get_sibling","pc":2,"origins":[[{"result":1}]]},
              {"op":"get_sibling","pc":3,"origins":[[{"result":2}]],"branch":{"when":true,"to":9}},
              {"op":"jin","pc":4,"operands":[{"small":11},{"variable":42}],"branch":{"when":false,"to":9}},
              {"op":"ret","pc":5,"guards":[{"pc":4,"when":true}]}]});
        let code = Code {
            ir: &ir,
            dispatcher: &Value::Null,
            bodies: HashMap::from([(1, rows(&ir["handler"])), (2, rows(&ir["release"]))]),
        };
        assert_eq!(release_verb(&code, 42, 60), Some("release"));
        assert_eq!(release_verb(&code, 43, 60), None);
        let body = rows(&ir["exit"]);
        assert_eq!(capacity(body, &body[4], 42), Some(2));
        assert_eq!(capacity(body, &body[4], 43), None);
    }
}

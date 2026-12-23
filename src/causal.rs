//! Regress containment and location goals through ZIL movement and placement rules.
use crate::{
    Goal, Search, State, Vm, entry, grammar::properties, ir, novelty::World, parent, syntax,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet, VecDeque};

pub fn objects(story: &[u8], vm: &Vm, directions: &BTreeMap<u8, Vec<&str>>) -> Result<Value> {
    let count = World::read(story)?.objects.len() / 9;
    let objects = (1..=count as u8).map(|id| {
        let exits = properties(story, entry(story, id))
            .filter_map(|(p, data)| directions.get(&p).map(|names| (names[0], data)))
            .collect::<BTreeMap<_,_>>();
        json!({"id":id,"parent":parent(story,id),"name":vm.get_object_name(id.into()),"exits":exits})
    }).collect();
    Ok(Value::Array(objects))
}

struct Producer {
    action: u8,
    arity: u8,
    direct: u8,
    destination: ir::Destination,
    template: String,
}

fn producers(tables: &syntax::Tables<'_>, analysis: &ir::Analysis) -> Vec<Producer> {
    let mut result = Vec::new();
    for &(verb, row) in &tables.rows {
        let action = row[7];
        for (direct, destination) in analysis.insertions(tables.actions[action as usize]) {
            if let Some(template) = tables.template(verb, &row) {
                result.push(Producer {
                    action,
                    arity: row[0],
                    direct,
                    destination,
                    template,
                });
            }
        }
    }
    result
}

fn pickup_handlers(tables: &syntax::Tables<'_>) -> Vec<usize> {
    tables
        .rows
        .iter()
        .filter(|(verb, row)| row[0] == 1 && row[1] == 0 && tables.verbs[verb].contains(&"get"))
        .map(|(_, row)| tables.actions[row[7] as usize])
        .collect()
}

pub fn player(story: &[u8], vm: &Vm) -> Result<Option<u8>> {
    let tables = syntax::parse(story, vm.entries())?;
    let pickups = pickup_handlers(&tables);
    let lifted = ir::Analysis::new(vm, story, &pickups)?;
    let count = World::read(story)?.objects.len() / 9;
    let destinations = pickups
        .into_iter()
        .flat_map(|pc| lifted.insertions(pc))
        .filter_map(|(_, dest)| match dest {
            ir::Destination::Object(id) => Some(id),
            ir::Destination::Global(0) => None,
            ir::Destination::Global(slot) => {
                let at = vm.globals_base() + 2 * usize::from(slot);
                let bytes = vm.debug_memory().get(at..at + 2)?;
                u8::try_from(u16::from_be_bytes([bytes[0], bytes[1]])).ok()
            }
        })
        .filter(|&id| id != 0 && usize::from(id) <= count)
        .collect::<HashSet<_>>();
    if destinations.len() == 1 {
        return Ok(destinations.into_iter().next());
    }
    Ok(vm.find_yourself().map(|v| v as u8))
}

pub fn handlers(story: &[u8], vm: &Vm, tables: &syntax::Tables<'_>) -> Result<Value> {
    let analysis = ir::Analysis::new(vm, story, &tables.actions)?;
    let mut report = syntax::report(tables, vm.entries().len());
    report["lifted"] = crate::lift::report(vm, story, &tables.actions, &analysis);
    let insertions = producers(tables, &analysis)
        .into_iter()
        .map(|p| {
            let mut fact =
                json!({"action":p.action,"source_global":p.direct,"template":p.template});
            match p.destination {
                ir::Destination::Global(i) => fact["destination_global"] = json!(i),
                ir::Destination::Object(id) => fact["destination_object"] = json!(id),
            }
            fact
        })
        .collect();
    report["insertions"] = Value::Array(insertions);
    Ok(report)
}

mod subgoals;
mod temporal;
pub(crate) use subgoals::open_mask;

struct Exit {
    to: u8,
    command: String,
    door: Option<u8>,
    guards: Vec<crate::relations::Attribute>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Guidance {
    Causal,
    Subgoals,
    Semantic,
    Temporal,
}

pub struct Plan {
    attributes: Vec<crate::relations::Attribute>,
    operators: Option<subgoals::Operators>,
    exits: Vec<Vec<Exit>>,
    distance: Vec<Vec<u16>>,
    actors: BTreeMap<u8, String>,
    targets: Vec<(u8, u8)>,
    take: Vec<String>,
    put: Vec<String>,
    deposit: bool,
    joint: bool,
    detours: bool,
    wait: Option<String>,
    waiting: bool,
    temporal: Option<temporal::Model>,
}

impl Plan {
    pub fn new(
        story: &[u8],
        vm: &Vm,
        start: &State,
        search: &Search,
        guidance: Guidance,
    ) -> Result<Option<Self>> {
        let subgoals = guidance >= Guidance::Subgoals;
        let temporal = guidance == Guidance::Temporal;
        let g = &search.generator;
        let player_id = if subgoals && g.grammar.is_some() && g.expedition.is_none() {
            player(story, vm)?
        } else {
            g.expedition
        };
        let (actors, n) = if let Some(a) = &g.actors {
            (
                a.actors
                    .iter()
                    .map(|(id, name)| (*id, format!("{name},")))
                    .collect::<BTreeMap<_, _>>(),
                a.nouns.len(),
            )
        } else if let (Some(id), Some(grammar)) = (player_id, &g.grammar) {
            (BTreeMap::from([(id, String::new())]), grammar.nouns.len())
        } else {
            return Ok(None);
        };
        let mem = &start.memory;
        let Some((&actor, _)) = actors.first_key_value() else {
            return Ok(None);
        };
        let current = if temporal && player_id == Some(actor) {
            let g = vm.globals_base();
            let room = u16::from_be_bytes([mem[g], mem[g + 1]]) as usize;
            if room > 0 && room < n {
                room as u8
            } else {
                parent(mem, actor)
            }
        } else {
            parent(mem, actor)
        };
        if current == 0 {
            return Ok(None);
        }
        let root = parent(mem, current);
        let room = |id: u8| id != 0 && (id as usize) < n && parent(mem, id) == root;
        let (targets, deposit) = match &search.goal {
            Goal::Room(name) if player_id.is_some() => (
                (1..n)
                    .map(|i| i as u8)
                    .filter(|&i| room(i) && vm.get_object_name(i.into()) == *name)
                    .map(|i| (actor, i))
                    .collect(),
                false,
            ),
            Goal::In(_) => (search.relations.as_ref().unwrap().targets.clone(), false),
            Goal::Deposit(_) => {
                let t = search.treasures.as_ref().unwrap();
                (t.items.iter().map(|&id| (id, t.case)).collect(), true)
            }
            _ => return Ok(None),
        };
        let attributes = search
            .relations
            .as_ref()
            .map(|r| r.attributes.clone())
            .unwrap_or_default();
        if targets.is_empty() && attributes.is_empty() {
            return Ok(None);
        }
        let tables = syntax::parse(story, vm.entries())?;
        let mut exits: Vec<Vec<Exit>> = (0..n).map(|_| Vec::new()).collect();
        let mut incoming = vec![Vec::new(); n];
        for (from, edges) in exits.iter_mut().enumerate().skip(1) {
            if !room(from as u8) {
                continue;
            }
            for (p, data) in properties(mem, entry(mem, from as u8)) {
                let Some(direction) = tables.directions.get(&p) else {
                    continue;
                };
                if subgoals && let [hi, lo, 0] = *data {
                    let base = 2 * usize::from(u16::from_be_bytes([hi, lo]));
                    for (to, guards) in ir::destinations(story, vm, base, n) {
                        if room(to) {
                            edges.push(Exit {
                                to,
                                command: direction[0].into(),
                                door: None,
                                guards,
                            });
                            incoming[to as usize].push(from);
                        }
                    }
                    continue;
                }
                let (to, door) = match *data {
                    [to] | [to, _, _, _] => (to, None),
                    [to, d, _, _, _] if (d as usize) < n => (to, Some(d)),
                    _ => continue,
                };
                if room(to) {
                    edges.push(Exit {
                        to,
                        command: direction[0].into(),
                        door,
                        guards: Vec::new(),
                    });
                    incoming[to as usize].push(from);
                }
            }
        }
        let mut distance = vec![Vec::new(); n];
        for (goal, dist) in distance.iter_mut().enumerate().skip(1) {
            if !room(goal as u8) {
                continue;
            }
            *dist = vec![u16::MAX; n];
            dist[goal] = 0;
            let mut queue = VecDeque::from([goal]);
            while let Some(to) = queue.pop_front() {
                for &from in &incoming[to] {
                    if dist[from] == u16::MAX {
                        dist[from] = dist[to] + 1;
                        queue.push_back(from);
                    }
                }
            }
        }
        let mut take = Vec::new();
        let mut put = Vec::new();
        let needs_moves = targets.iter().any(|(child, _)| !actors.contains_key(child));
        let analysis = (needs_moves || subgoals)
            .then(|| ir::Analysis::new(vm, story, &tables.actions))
            .transpose()?;
        if needs_moves && let Some(analysis) = &analysis {
            let effects = producers(&tables, analysis);
            let pickups = pickup_handlers(&tables)
                .into_iter()
                .flat_map(|base| analysis.insertions(base))
                .collect::<Vec<_>>();
            for one in effects.iter().filter(|e| {
                e.arity == 1 && (pickups.is_empty() || pickups.contains(&(e.direct, e.destination)))
            }) {
                for two in effects.iter().filter(|e| {
                    e.direct == one.direct && e.destination != one.destination && e.arity == 2
                }) {
                    take.push(one.template.clone());
                    put.push(two.template.clone());
                }
            }
            take.sort();
            take.dedup();
            put.sort();
            put.dedup();
        }
        eprintln!(
            "causal targets={} rooms={} pickup_forms={} placement_forms={}",
            targets.len(),
            distance.iter().filter(|d| !d.is_empty()).count(),
            take.len(),
            put.len()
        );
        let wait = tables.rows.iter().find_map(|&(verb, row)| {
            (row[0] == 0 && tables.verbs[&verb].contains(&"wait"))
                .then(|| tables.verbs[&verb][0].to_owned())
        });
        let operators = analysis
            .as_ref()
            .filter(|_| subgoals)
            .map(|a| subgoals::Operators::read(a, &tables, guidance));
        let temporal = if temporal
            && player_id == Some(actor)
            && wait.is_some()
            && let Some(a) = analysis.as_ref()
        {
            Some(temporal::Model::new(&tables, a, actor, start))
        } else {
            None
        };
        Ok(Some(Self {
            temporal,
            operators,
            joint: search.relations.is_some(),
            detours: false,
            attributes,
            wait,
            waiting: false,
            exits,
            distance,
            actors,
            targets,
            take,
            put,
            deposit,
        }))
    }

    pub fn uses_subgoals(&self) -> bool {
        self.operators.is_some()
    }

    pub fn allow_detours(&mut self) -> bool {
        if self.detours || !self.uses_subgoals() {
            return false;
        }
        self.detours = true;
        true
    }

    pub fn allow_wait(&mut self) -> bool {
        if self.waiting || self.wait.is_none() || self.actors.values().any(|p| !p.is_empty()) {
            return false;
        }
        self.waiting = true;
        true
    }

    fn location(&self, mem: &[u8], mut id: u8) -> Option<u8> {
        for _ in 0..self.distance.len() {
            if id == 0 {
                return None;
            }
            if !self.distance[id as usize].is_empty() {
                return Some(id);
            }
            id = parent(mem, id);
        }
        None
    }

    fn trip(&self, mem: &[u8], child: u8, dest: u8) -> Option<(u8, u8, usize)> {
        let p = parent(mem, child);
        let movement = self.actors.contains_key(&child);
        let actor = if movement {
            child
        } else if self.actors.contains_key(&dest) {
            dest
        } else if self.actors.len() == 1 {
            *self.actors.first_key_value().unwrap().0
        } else {
            return None;
        };
        let origin = parent(mem, actor) as usize;
        let placement = p == actor;
        let target = self.location(mem, if movement || placement { dest } else { child })?;
        let mut cost = usize::from(self.distance[target as usize][origin]) + usize::from(!movement);
        if !movement && !placement && dest != actor {
            let room = self.location(mem, dest)?;
            cost += usize::from(self.distance[room as usize][target as usize]) + 1;
        }
        Some((actor, target, cost))
    }

    /// Return the least relaxed cost excluded by the current horizon.
    pub fn select(
        &self,
        g: &crate::Generator,
        state: &State,
        remaining: usize,
        commands: &mut Vec<String>,
    ) -> usize {
        let mem = &state.memory;
        let names = match (&g.actors, &g.grammar) {
            (Some(a), _) => &a.nouns,
            (_, Some(grammar)) => &grammar.nouns,
            _ => unreachable!("causal plan requires an object vocabulary"),
        };
        if let Some(operators) = &self.operators {
            if self.joint
                && self.targets.iter().any(|&(actor, target)| {
                    self.actors.contains_key(&actor)
                        && self.distance[target as usize]
                            .get(parent(mem, actor) as usize)
                            .is_some_and(|&d| d != u16::MAX && usize::from(d) > remaining)
                })
            {
                commands.clear();
                return usize::MAX;
            }
            let deferred = self.regress(operators, names, mem, remaining, commands);
            if !g.prompt_words.is_empty() {
                *commands = g.with_prompt_words(state, std::mem::take(commands));
            }
            self.add_wait(commands);
            return deferred;
        }
        let mut deferred = usize::MAX;
        let mut wanted = HashSet::new();
        let held = self.deposit
            && self
                .targets
                .iter()
                .any(|&(child, _)| self.actors.contains_key(&parent(mem, child)));
        let mut preparing = HashSet::new();
        for item in &self.attributes {
            if item.holds(mem) {
                continue;
            }
            let carrier = parent(mem, item.id);
            if let Some(prefix) = self.actors.get(&carrier) {
                for name in &names[item.id as usize] {
                    wanted.insert(format!("{prefix}light {name}"));
                }
                preparing.insert(carrier);
            }
        }
        for &(child, dest) in &self.targets {
            let p = parent(mem, child);
            if preparing.contains(&child) || p == dest || (held && !self.actors.contains_key(&p)) {
                continue;
            }
            let Some((actor, target, cost)) = self.trip(mem, child, dest) else {
                continue;
            };
            let movement = self.actors.contains_key(&child);
            let placement = p == actor;
            let prefix = &self.actors[&actor];
            let origin = parent(mem, actor) as usize;
            if cost > remaining {
                deferred = deferred.min(cost);
                continue;
            }
            if origin != target as usize {
                let d = &self.distance[target as usize];
                for edge in &self.exits[origin] {
                    if d[edge.to as usize] >= d[origin] {
                        continue;
                    }
                    wanted.insert(format!("{prefix}{}", edge.command));
                    if let Some(door) = edge.door {
                        for noun in &names[door as usize] {
                            wanted.insert(format!("{prefix}open {noun}"));
                        }
                    }
                }
            } else if !movement {
                let container = if placement { dest } else { p };
                for noun in &names[container as usize] {
                    wanted.insert(format!("{prefix}open {noun}"));
                }
                for noun in &names[child as usize] {
                    if placement {
                        for target in &names[dest as usize] {
                            for t in &self.put {
                                wanted.insert(format!(
                                    "{prefix}{}",
                                    t.replace("<direct>", noun).replace("<indirect>", target)
                                ));
                            }
                        }
                    } else {
                        for t in &self.take {
                            wanted.insert(format!("{prefix}{}", t.replace("<direct>", noun)));
                        }
                    }
                }
            }
        }
        commands.retain(|cmd| wanted.contains(cmd));
        self.add_wait(commands);
        deferred
    }

    fn add_wait(&self, commands: &mut Vec<String>) {
        if self.waiting
            && let Some(wait) = &self.wait
            && !commands.contains(wait)
        {
            commands.push(wait.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Goal, solve};
    use anyhow::Result;
    use std::fs;

    fn route(game: &str, goal: &str, depth: usize, options: &[&str]) -> Result<Vec<String>> {
        let story = fs::read(format!("target/{game}.z3"))?;
        let commands = std::iter::once("--causal")
            .chain(options.iter().copied())
            .map(String::from)
            .collect();
        solve(&story, Goal::parse(goal)?, depth, 1, commands)
    }

    #[test]
    fn literal_carrier_and_nested_pickup() -> Result<()> {
        let flags = ["--graph", "--explore"];
        assert_eq!(
            route("planetfall", "in=ID card:player", 1, &flags)?,
            ["get card"]
        );
        assert_eq!(
            route("planetfall", "room=Deck Eight", 2, &flags)?,
            ["u", "u"]
        );
        Ok(())
    }

    #[test]
    fn room_and_door() -> Result<()> {
        let path = route("zork1", "room=Kitchen", 4, &["--graph", "--explore"])?;
        assert_eq!(path, ["n", "e", "open window", "w"]);
        Ok(())
    }

    #[test]
    fn fallback_for_compound_command() -> Result<()> {
        let flag = format!("target/fallback-{}.jsonl", std::process::id());
        let path = route(
            "zork1",
            "room=Behind House",
            1,
            &[
                "--graph",
                "--explore",
                &format!("--facts={flag}"),
                "north. east",
            ],
        )?;
        assert_eq!(path, ["north. east"]);
        let facts = fs::read_to_string(&flag)?;
        fs::remove_file(flag)?;
        let headers = facts
            .lines()
            .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
            .filter_map(|r| r["causal"].as_bool())
            .collect::<Vec<_>>();
        assert_eq!(headers, [true, false]);
        Ok(())
    }

    #[test]
    fn two_actors_and_nested_objects() -> Result<()> {
        let path = route(
            "suspended",
            "in=tres:Poet;quart:Sensa",
            6,
            &["--strong", "--actors"],
        )?;
        assert_eq!(path.len(), 6);
        assert!(path.iter().any(|s| s == "poet,get tres"));
        assert!(path.iter().any(|s| s == "sensa,get quart"));
        Ok(())
    }

    #[test]
    fn regress_pickup_and_return() -> Result<()> {
        let path = route("zork1", "deposit=1", 55, &["--graph", "--explore"])?;
        assert_eq!(path.len(), 12);
        assert!(path.iter().any(|s| s == "get egg"));
        assert_eq!(path.last().unwrap(), "put egg in case");
        Ok(())
    }
}

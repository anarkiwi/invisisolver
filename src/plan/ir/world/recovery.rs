//! Regress tested containment barriers at refused parser bindings.
use super::super::{facts, handlers, timer};
use super::*;
use crate::parser::Intent;

pub(super) struct Writer {
    command: usize,
    requires: Vec<Leaf>,
}

impl World {
    pub(in crate::plan::ir) fn bind_access(
        &mut self,
        code: &Code,
        vm: &Vm,
        targets: &BTreeSet<(u16, u16)>,
        syntax: &crate::parser::Syntax,
    ) {
        let ir = code.ir;
        let containers: BTreeSet<_> = targets
            .iter()
            .flat_map(|&(item, _)| self.ancestors(vm, item))
            .collect();
        let (Some(direct), Some(actor)) = (
            role(code.dispatcher, "direct"),
            role(code.dispatcher, "actor"),
        ) else {
            return;
        };
        if self.actors.len() > 1 {
            self.placements(
                code,
                targets,
                direct,
                |id| syntax.distinct(id).or_else(|| noun(code, id)),
                true,
            );
        }
        if containers.is_empty() {
            return;
        }
        let mut generic = BTreeSet::new();
        for row in code.unary() {
            for site in handler(code, row).into_iter().flatten() {
                for e in rows(&site["effects"]) {
                    if e["kind"] == "attribute"
                        && e["object"]["variable"] == direct
                        && e["value"] == true
                        && let Some(bit @ 0..32) = literal(&e["attribute"])
                    {
                        generic.insert(bit);
                    }
                }
            }
        }
        let mut actions = BTreeMap::<_, Vec<_>>::new();
        // An action on a different object can control access to a container.
        for obj in rows(&ir["objects"]) {
            let Some(receiver) = obj["id"].as_u64() else {
                continue;
            };
            let Some(body) = code.handler(receiver) else {
                continue;
            };
            for site in body {
                for e in rows(&site["effects"]) {
                    let Some(Leaf::Flag(id, bit, true)) = timer::fact(e) else {
                        continue;
                    };
                    if !containers.contains(&id) {
                        continue;
                    }
                    let verbs = code.actions(body, site);
                    let Some(noun) = handlers::phrase(ir, receiver) else {
                        continue;
                    };
                    for row in code
                        .unary()
                        .filter(|r| r["action"].as_u64().is_some_and(|a| verbs.contains(&a)))
                    {
                        if let Some(verb) = aliases(row).next() {
                            actions.entry((id, bit)).or_default().push((
                                format!("{verb} {noun}"),
                                facts::requirements(code, body, site),
                            ));
                        }
                    }
                }
            }
        }
        for id in containers {
            for &bit in &generic {
                let key = (id, bit as u8);
                if actions.contains_key(&key) {
                    continue;
                }
                let mut rules = vec![];
                code.attribute(id.into(), bit, true, "", &mut rules);
                if let Some(rule) = rules.into_iter().next() {
                    actions.insert(key, vec![(rule.command, rule.requires)]);
                }
            }
        }
        let mut transfers = BTreeSet::new();
        for (key, ways) in actions {
            for (word, tests) in ways {
                let Some(requires) = tests
                    .iter()
                    .map(|s| match goal::Test::atom(s, vm.game.story(), vm) {
                        Ok(goal::Test::Leaf(test, _)) => Some(test),
                        _ => None,
                    })
                    .collect::<Option<Vec<Leaf>>>()
                else {
                    continue;
                };
                for guard in &requires {
                    if let Leaf::Parent(item, dest) = *guard
                        && !targets.contains(&(item, dest))
                    {
                        transfers.insert((item, dest));
                    }
                }
                let command = self.word(word);
                self.access_writers
                    .entry(key)
                    .or_default()
                    .push(Writer { command, requires });
            }
        }
        if !transfers.is_empty() {
            let holders = transfers
                .iter()
                .map(|&(_, dest)| dest)
                .collect::<BTreeSet<_>>();
            let occupants = (1..=vm.game.objects())
                .filter(|&id| holders.contains(&objects::parent(vm.memory(), id)));
            let items = transfers
                .iter()
                .map(|&(item, _)| item)
                .chain(occupants)
                .filter(|&item| !self.take.keys().any(|&(_, i)| i == item))
                .collect();
            self.inventory(code, vm, &transfers, &items, (actor, direct), Some(syntax));
        }
    }

    fn ancestors(&self, vm: &Vm, item: u16) -> Vec<u16> {
        let mem = vm.memory();
        let mut path = vec![];
        if item == 0 || item > vm.game.objects() {
            return path;
        }
        let mut parent = objects::parent(mem, item);
        while parent != 0
            && !self.rooms.contains(&parent)
            && !self.actors.contains_key(&parent)
            && parent != goal::global(mem, 0) as u16
        {
            if parent > vm.game.objects() || path.contains(&parent) || parent == item {
                return vec![];
            }
            path.push(parent);
            parent = objects::parent(mem, parent);
        }
        path
    }

    // Try another actor only when the IR also supplies a route to the recipient.
    pub(crate) fn assistants(
        &self,
        mem: &[u8],
        command: usize,
        refused: &[Intent],
    ) -> BTreeSet<Leaf> {
        let mut alternatives = BTreeSet::new();
        for intent in refused {
            let Some(to) = intent.actor.or_else(|| self.primary()) else {
                continue;
            };
            let item = intent.direct;
            if !self.actors.contains_key(&to)
                || !self.insert.contains_key(&(item, to))
                || self
                    .pickup(mem, to, item)
                    .is_none_or(|w| self.actors[&to].commands[w] != command)
            {
                continue;
            }
            for &who in self.actors.keys() {
                if who != to && self.pickup(mem, who, item).is_some() {
                    alternatives.insert(Leaf::Parent(item, who));
                }
            }
        }
        alternatives
    }

    pub(crate) fn obstruction(
        &self,
        vm: &Vm,
        command: usize,
        hit: Intent,
        tests: &Crossings,
    ) -> Option<Vec<usize>> {
        let actor = hit.actor?;
        let agent = self.actors.get(&actor)?;
        let holder = hit.indirect;
        if self.actors.contains_key(&holder) {
            return None;
        }
        let moves = self.insert.get(&(hit.direct, holder))?;
        if !moves.iter().any(|&word| agent.commands[word] == command)
            || objects::parent(vm.memory(), hit.direct) != actor
        {
            return None;
        }
        let child = tests.observed_child(vm, holder)?;
        if child == actor
            || child > vm.game.objects()
            || objects::parent(vm.memory(), child) != holder
        {
            return None;
        }
        let mem = vm.memory();
        let options = self
            .local_agents(mem, actor)
            .filter_map(|(who, a)| self.pickup(mem, who, child).map(|word| a.commands[word]))
            .collect::<Vec<_>>();
        (!options.is_empty()).then_some(options)
    }

    pub(crate) fn blocked_access(
        &self,
        vm: &Vm,
        intents: &[Intent],
        tests: &Crossings,
    ) -> BTreeSet<Barrier> {
        let mut found = BTreeSet::new();
        if intents.is_empty() {
            return found;
        }
        let attributes = tests.attributes(vm);
        for intent in intents {
            let Some(actor) = intent.actor.or_else(|| self.primary()) else {
                continue;
            };
            for item in [intent.direct, intent.indirect] {
                let containers = self.ancestors(vm, item);
                for &(holder, bit, set) in &attributes {
                    if !set
                        && containers.contains(&holder)
                        && self.access_writers.contains_key(&(holder, bit))
                    {
                        let barrier = Barrier {
                            item,
                            holder,
                            bit,
                            actor,
                        };
                        if self.closed(vm, barrier) {
                            found.insert(barrier);
                        }
                    }
                }
            }
        }
        found
    }

    pub(crate) fn closed(&self, vm: &Vm, b: Barrier) -> bool {
        let mem = vm.memory();
        let parent = objects::parent(mem, b.holder);
        self.actors.contains_key(&b.actor)
            && !objects::flag(mem, b.holder, b.bit)
            && self.ancestors(vm, b.item).contains(&b.holder)
            && (parent == b.actor
                || if self.primary() == Some(b.actor) {
                    parent == goal::global(mem, 0) as u16
                } else {
                    self.location(mem, b.actor).is_some_and(|r| r.0 == parent)
                })
    }

    fn local_agents<'a>(
        &'a self,
        mem: &'a [u8],
        actor: u16,
    ) -> impl Iterator<Item = (u16, &'a Actor)> + 'a {
        let room = self.location(mem, actor).map(|r| r.0);
        self.actors.iter().filter_map(move |(&who, a)| {
            (who == actor || room.is_some() && self.location(mem, who).map(|r| r.0) == room)
                .then_some((who, a))
        })
    }

    pub(crate) fn enablers<'a>(
        &'a self,
        vm: &'a Vm,
        b: Barrier,
    ) -> impl Iterator<Item = (Vec<usize>, &'a [Leaf])> + 'a {
        let mem = vm.memory();
        self.access_writers[&(b.holder, b.bit)]
            .iter()
            .map(move |w| {
                let commands = self
                    .local_agents(mem, b.actor)
                    .filter(|&(who, _)| who == b.actor || objects::parent(mem, b.holder) != b.actor)
                    .map(|(_, a)| a.commands[w.command])
                    .collect();
                (commands, w.requires.as_slice())
            })
    }
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
pub(crate) struct Barrier {
    actor: u16,
    item: u16,
    holder: u16,
    bit: u8,
}

impl Barrier {
    pub(crate) fn condition(self) -> Leaf {
        Leaf::Flag(self.holder, self.bit, true)
    }
}

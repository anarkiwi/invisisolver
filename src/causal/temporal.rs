//! Regression through turn-driven effects, with one VM edge per input.
use super::{Plan, parent, syntax};
use crate::{ir, relations::Attribute};
use std::collections::BTreeSet;

pub(super) struct Model {
    actor: u8,
    initial: crate::State,
    enter: BTreeSet<String>,
    leave: BTreeSet<String>,
    active: bool,
}

impl Model {
    pub fn new(
        tables: &syntax::Tables<'_>,
        a: &ir::Analysis,
        actor: u8,
        start: &crate::State,
    ) -> Self {
        let mut enter = BTreeSet::new();
        let mut leave = BTreeSet::new();
        let mut actions = BTreeSet::new();
        for &(verb, row) in &tables.rows {
            if row[0] != 1 {
                continue;
            }
            let Some(form) = tables.template(verb, &row) else {
                continue;
            };
            if !actions.insert(row[7]) {
                continue;
            }
            for slot in a.actor_moves(tables.actions[row[7] as usize], actor) {
                if slot == 0 {
                    leave.insert(form.clone());
                } else {
                    enter.insert(form.clone());
                }
            }
        }
        Self {
            actor,
            initial: start.clone(),
            enter,
            leave,
            active: false,
        }
    }
}

impl Plan {
    pub fn forecasting(&self) -> bool {
        self.temporal.as_ref().is_some_and(|m| m.active)
    }

    pub fn forecast_pass(&mut self) -> bool {
        let Some(model) = &mut self.temporal else {
            return false;
        };
        if model.active {
            self.temporal = None;
            return false;
        }
        model.active = true;
        true
    }

    pub fn temporal_commands(
        &self,
        mem: &[u8],
        grammar: &crate::grammar::Grammar,
        events: &[ir::Event],
        commands: &mut Vec<String>,
    ) {
        let Some(model) = self.temporal.as_ref().filter(|m| m.active) else {
            return;
        };
        let actor = model.actor;
        let Some(room) = self.location(mem, actor) else {
            return;
        };
        let owner = parent(mem, actor);
        let mut wanted = BTreeSet::new();
        let mut containers = BTreeSet::new();
        for &(id, dest) in &self.targets {
            if id == actor && self.distance[dest as usize].is_empty() {
                containers.insert(dest);
            }
        }
        for event in events {
            if event.actor == actor
                && usize::from(event.container) < grammar.nouns.len()
                && event.inside != event.random
            {
                containers.insert(event.container);
            }
        }
        let unary = |out: &mut BTreeSet<String>, forms: &BTreeSet<String>, id: u8| {
            if let Some(noun) = grammar.noun(mem, id) {
                out.extend(forms.iter().map(|form| form.replace("<direct>", noun)));
            }
        };
        let open = self.operators.as_ref().and_then(|ops| ops.open);
        let accessible = |edge: &super::Exit, mem: &[u8]| {
            edge.door.zip(open).is_none_or(|(id, mask)| {
                Attribute {
                    id,
                    mask,
                    set: true,
                }
                .holds(mem)
            }) && edge.guards.iter().all(|attr| attr.holds(mem))
        };
        for &id in &containers {
            if owner == id {
                continue;
            }
            if owner != room {
                unary(&mut wanted, &model.leave, owner);
            } else if parent(mem, id) == room {
                unary(&mut wanted, &model.enter, id);
            } else if let Some(dest) = self.location(mem, id) {
                let dist = &self.distance[dest as usize];
                for edge in &self.exits[room as usize] {
                    if dist[edge.to as usize] < dist[room as usize] && accessible(edge, mem) {
                        wanted.insert(edge.command.clone());
                    }
                }
            }
        }
        let initial = &model.initial.memory;
        let changed = owner != parent(initial, actor)
            || self.targets.iter().any(|&(id, dest)| {
                parent(mem, id) != parent(initial, id) || parent(mem, dest) != parent(initial, dest)
            })
            || self
                .attributes
                .iter()
                .any(|attr| attr.holds(mem) != attr.holds(initial))
            || self.exits[room as usize]
                .iter()
                .any(|edge| accessible(edge, mem) && !accessible(edge, initial))
            || (owner != room
                && (1..self.distance.len()).any(|id| {
                    let id = id as u8;
                    parent(mem, id) == room && parent(initial, id) != room
                }));
        if containers.is_empty() && changed {
            if owner != room {
                unary(&mut wanted, &model.leave, owner);
            } else {
                let exits = &self.exits[room as usize];
                for command in commands.iter() {
                    let mut matching = exits
                        .iter()
                        .filter(|edge| edge.command == *command)
                        .peekable();
                    if matching.peek().is_none() || matching.any(|edge| accessible(edge, mem)) {
                        wanted.insert(command.clone());
                    }
                }
            }
        }
        commands.clear();
        commands.extend(wanted);
        if let Some(wait) = &self.wait
            && !commands.contains(wait)
        {
            commands.push(wait.clone());
        }
    }
}

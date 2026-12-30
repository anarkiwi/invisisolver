//! Local strategy state beneath a milestone. Only the milestone can record success.
use super::{Budget, Clock, Expr, Predicate, View};
use crate::goal::{Leaf, Test};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    initial: String,
    when: Option<Expr>,
    states: Vec<State>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    id: String,
    target: Option<Expr>,
    via: Option<String>,
    within: Option<usize>,
    budget: Option<Budget>,
    #[serde(rename = "while")]
    keep: Option<Expr>,
    #[serde(default)]
    transitions: Vec<Edge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    when: Expr,
    to: String,
}

pub(super) struct Machine<'a> {
    initial: usize,
    when: Option<Predicate>,
    pub(super) states: Vec<Step<'a>>,
}

pub(super) struct Step<'a> {
    id: &'a str,
    pub(super) target: Option<Predicate>,
    pub(super) via: Option<Leaf>,
    pub(super) within: Option<usize>,
    budget: Option<Budget>,
    pub(super) keep: Option<Predicate>,
    edges: Vec<(Predicate, usize)>,
}

impl Spec {
    pub(super) fn compile<'a>(
        &'a self,
        parse: &mut impl FnMut(&Expr) -> Result<Predicate>,
    ) -> Result<Machine<'a>> {
        let mut names = BTreeMap::new();
        for (i, s) in self.states.iter().enumerate() {
            ensure!(
                !s.id.trim().is_empty() && names.insert(&s.id, i).is_none(),
                "invalid or duplicate state {:?}",
                s.id
            );
            if let Some(b) = s.budget {
                b.validate()?;
            }
            ensure!(s.within != Some(0), "empty deadline in {}", s.id);
        }
        let lookup = |id: &String| {
            names
                .get(id)
                .copied()
                .with_context(|| format!("unknown state {id}"))
        };
        let initial = lookup(&self.initial)?;
        let states = self
            .states
            .iter()
            .map(|s| {
                Ok(Step {
                    id: &s.id,
                    via: s
                        .via
                        .as_ref()
                        .map(|v| match parse(&Expr::Atom(v.clone()))? {
                            Predicate::Goal(Test::Leaf(
                                leaf @ (Leaf::Parent(..)
                                | Leaf::Global(..)
                                | Leaf::Flag(..)
                                | Leaf::Property(..)
                                | Leaf::Here(_)
                                | Leaf::Room(_)),
                                _,
                            )) => Ok(leaf),
                            _ => anyhow::bail!("via needs a state atom"),
                        })
                        .transpose()?,
                    target: s.target.as_ref().map(&mut *parse).transpose()?,
                    keep: s.keep.as_ref().map(&mut *parse).transpose()?,
                    within: s.within,
                    budget: s.budget,
                    edges: s
                        .transitions
                        .iter()
                        .map(|e| Ok((parse(&e.when)?, lookup(&e.to)?)))
                        .collect::<Result<_>>()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut seen = BTreeSet::new();
        let mut stack = vec![initial];
        while let Some(i) = stack.pop() {
            if seen.insert(i) {
                stack.extend(states[i].edges.iter().map(|(_, j)| *j));
            }
        }
        for (i, s) in states.iter().enumerate() {
            ensure!(seen.contains(&i), "unreachable state {}", s.id);
        }
        Ok(Machine {
            initial,
            states,
            when: self.when.as_ref().map(parse).transpose()?,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Cursor {
    pub(super) state: usize,
    pub(super) entered: usize,
    pub(super) clock: Option<Clock>,
}

impl Cursor {
    pub(super) fn check_budget(&mut self, view: &View, n: usize) -> Option<Value> {
        let mut error = self.clock.as_mut()?.advance(view)?;
        error["entered"] = json!(self.entered);
        error["at"] = json!(n);
        Some(error)
    }
}

pub(super) type Log<'a> = BTreeMap<&'a str, Vec<Value>>;

impl<'a> Machine<'a> {
    pub(super) fn constraints_only(&mut self) -> bool {
        for state in &mut self.states {
            state.target = None;
            state.via = None;
        }
        self.states
            .iter()
            .any(|s| s.within.is_some() || s.budget.is_some() || s.keep.is_some())
    }

    pub(super) fn advance(
        &self,
        id: &'a str,
        cursor: &mut Option<Cursor>,
        view: &View,
        n: usize,
        mut log: Option<&mut Log<'a>>,
    ) -> Option<Value> {
        let mut enter = |state: usize| {
            if let Some(trace) = log.as_mut() {
                trace
                    .entry(id)
                    .or_default()
                    .push(json!({"state":self.states[state].id,"at":n}));
            }
            Cursor {
                state,
                entered: n,
                clock: self.states[state].budget.map(|b| b.start(view)),
            }
        };
        if cursor.is_none() && self.when.as_ref().is_some_and(|p| !p.holds(view)) {
            return None;
        }
        let at = cursor.get_or_insert_with(|| enter(self.initial));
        if let Some((_, to)) = self.states[at.state]
            .edges
            .iter()
            .find(|(test, _)| test.holds(view))
        {
            *at = enter(*to);
        }
        let step = &self.states[at.state];
        let reason = if step.keep.as_ref().is_some_and(|p| !p.holds(view)) {
            "while"
        } else if step.within.is_some_and(|limit| n - at.entered >= limit) {
            "deadline"
        } else {
            return None;
        };
        Some(json!({"milestone":id,"state":step.id,"entered":at.entered,"at":n,"reason":reason}))
    }
}

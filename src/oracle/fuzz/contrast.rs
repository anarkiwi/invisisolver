use super::{Experiment, Swap, minimize};
use crate::{Outcome, State, Vm, World, entry, graph::observe, play};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) struct Contrast {
    pub fields: BTreeSet<usize>,
    pub chain: Vec<Value>,
}

struct Step<'a> {
    exp: &'a Experiment<'a>,
    index: usize,
    alternate: &'a State,
    command: usize,
    expected: &'a [usize],
}

impl Step<'_> {
    fn accepts(&self, outcome: Outcome) -> bool {
        if self.expected.is_empty() {
            return if self.index + 1 == self.exp.states.len() {
                matches!(self.exp.target.check(outcome), Outcome::Hit)
            } else {
                matches!(outcome, Outcome::Next(_))
            };
        }
        let Outcome::Next(state) = outcome else {
            return false;
        };
        let reference = &self.exp.states[self.index + 1].memory;
        self.expected
            .iter()
            .all(|&x| state.memory[x] == reference[x])
    }

    fn explain(&self, vm: &mut Vm, repair: bool) -> Result<(Value, Vec<usize>)> {
        let i = self.index;
        let base = &self.exp.states[i];
        let cmd = self.exp.commands[i];
        let alt_cmd = self.exp.commands[self.command];
        let (source, source_cmd, recipient, recipient_cmd) = if repair {
            (base, cmd, self.alternate, alt_cmd)
        } else {
            (self.alternate, alt_cmd, base, cmd)
        };
        vm.resume_prompt(source);
        vm.trace_prompt();
        vm.handle_input(source_cmd.to_owned());
        let outcome = crate::advance(vm, &self.exp.target.goal, false)?;
        let (_, events) = vm.finish_trace();
        ensure!(
            self.accepts(outcome) == repair,
            "expected contrast at step {}",
            i + 1
        );
        let mut choices = vec![];
        let mut fields = vec![];
        if cmd != alt_cmd {
            choices.push(0);
        }
        let objects = entry(&base.memory, 1);
        let end = objects + World::read(&base.memory)?.objects.len();
        let mut other = Vec::new();
        let globals = vm.globals_base();
        let mut visited = vec![false; base.memory.len()];
        for (write, at, len) in events {
            let mut unit = Vec::new();
            for x in at..(at + len).min(visited.len()) {
                if std::mem::replace(&mut visited[x], true)
                    || write
                    || base.memory[x] == self.alternate.memory[x]
                {
                    continue;
                }
                if (objects..end).contains(&x) && (x - objects) % 9 < 4
                    || (globals..globals + 480).contains(&x)
                {
                    unit.push(x);
                } else {
                    other.push(x);
                }
            }
            if !unit.is_empty() {
                fields.push(unit);
            }
        }
        for &x in self.expected {
            if !visited[x] && base.memory[x] != self.alternate.memory[x] {
                fields.push(vec![x]);
            }
        }
        choices.extend(1..=fields.len());
        let mix = |edits: &[usize], reverse: bool| {
            let (from, to, a, b) = if reverse {
                (self.alternate, base, alt_cmd, cmd)
            } else {
                (base, self.alternate, cmd, alt_cmd)
            };
            let mut p = (**from).clone();
            let mut action = a;
            for &id in edits {
                if id == 0 {
                    action = b;
                } else {
                    for &x in &fields[id - 1] {
                        p.memory[x] = to.memory[x];
                    }
                }
            }
            (p, action)
        };
        let simulate = |vm: &mut Vm, edits: &[usize], reverse: bool| -> Result<bool> {
            let (state, action) = mix(edits, reverse);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                play(vm, &state, action, &self.exp.target.goal, false)
            }))
            .map_err(|_| anyhow::anyhow!("invalid synthetic state"))??;
            Ok(self.accepts(result))
        };
        let edits = (|| -> Result<_> {
            let mut switches = |edits: &[usize]| Ok(simulate(vm, edits, repair)? == repair);
            ensure!(
                !choices.is_empty() && switches(&choices)?,
                "not separated by memory and command"
            );
            minimize::reduce(choices, switches)
        })();
        let edits = match edits {
            Ok(edits) => edits,
            Err(e) => {
                vm.ui.0.clear();
                return Ok((
                    json!({"turn":i+1,"unresolved":e.to_string(),"other_reads":other}),
                    vec![],
                ));
            }
        };
        let (edited, action) = mix(&edits, repair);
        let reference = observe(
            vm,
            recipient,
            recipient_cmd,
            &self.exp.target.goal,
            false,
            true,
        )?
        .pop()
        .unwrap();
        let contrast = observe(
            vm,
            &std::sync::Arc::new(edited),
            action,
            &self.exp.target.goal,
            false,
            true,
        )?
        .pop()
        .unwrap();
        ensure!(
            self.accepts(reference.result) != repair && self.accepts(contrast.result) == repair,
            "unstable intervention"
        );
        let split = reference
            .choices
            .branches
            .iter()
            .zip(&contrast.choices.branches)
            .find(|(a, b)| a != b)
            .map(|(a, b)| json!({"base":a,"edited":b}));
        let reciprocal = simulate(vm, &edits, !repair).ok().map(|x| x != repair);
        vm.ui.0.clear();
        let offsets = edits
            .iter()
            .filter(|&&x| x != 0)
            .flat_map(|&id| fields[id - 1].iter().copied())
            .collect::<Vec<_>>();
        let changes = offsets
            .iter()
            .map(|&x| {
                [
                    x,
                    base.memory[x] as usize,
                    self.alternate.memory[x] as usize,
                ]
            })
            .collect::<Vec<_>>();
        Ok((
            json!({"turn":i+1,"command_changed":edits.contains(&0),"bytes":changes,"requires":self.expected,
                   "first_branch":split,"restores":if repair{Some(true)}else{reciprocal},"breaks":if repair{reciprocal}else{Some(true)},"direction":if repair{"repair"}else{"break"}}),
            offsets,
        ))
    }
}

impl Experiment<'_> {
    pub(super) fn explain(&self, vm: &mut Vm, swap: Swap, path: &[State]) -> Result<Contrast> {
        let mut result = Contrast {
            chain: vec![],
            fields: BTreeSet::new(),
        };
        let mut expected = Vec::new();
        for i in (swap.0..path.len()).rev() {
            if !expected.is_empty()
                && expected.iter().all(|&x| {
                    self.states[i].memory[x] == self.states[i + 1].memory[x]
                        && path[i].memory[x] == path[i + 1].memory[x]
                })
            {
                continue;
            }
            let step = Step {
                exp: self,
                index: i,
                alternate: &path[i],
                command: swap.index(i),
                expected: &expected,
            };
            let (mut edge, mut next) = step.explain(vm, true)?;
            if expected.is_empty() && edge.get("unresolved").is_some() {
                (edge, next) = step.explain(vm, false)?;
            }
            let last_change = |states: &[State], x: usize| {
                (1..=i)
                    .rev()
                    .find(|&j| states[j].memory[x] != states[j - 1].memory[x])
            };
            if !next.is_empty() {
                edge["last_change"] = json!(
                    next.iter()
                        .map(|&x| (x, last_change(self.states, x), last_change(path, x)))
                        .collect::<Vec<_>>()
                );
            }
            result.chain.push(edge);
            result.fields.extend(&next);
            if next.is_empty() {
                break;
            }
            expected = next;
        }
        Ok(result)
    }
}

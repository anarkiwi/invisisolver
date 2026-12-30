//! Straight-line symbolic execution from routine entry along branch fallthrough.
use super::{Event, Instruction, Operand, State, pure};
use anyhow::Result;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
enum Term {
    Constant(u16),
    Local(u8),
    Global(u8),
    Apply(String, Vec<usize>),
}

#[derive(Serialize)]
enum Effect {
    Write(u8, usize),
    Branch(bool, usize),
}

#[derive(Serialize)]
pub(in crate::audit) struct Summary {
    terms: Vec<Term>,
    effects: Vec<(u32, Effect, usize)>,
}

impl Summary {
    pub(super) fn compile(mut pc: u32, code: &HashMap<u32, Instruction>) -> Option<Self> {
        let mut terms = vec![];
        let mut effects = vec![];
        let mut vars = HashMap::new();
        let mut stack = vec![];
        let mut offset = 0;
        while let Some(i) = code.get(&pc) {
            let op = i.op.as_str();
            if op != "store" && pure(op, i.operands.len()).is_none() {
                break;
            }
            let mut args = vec![];
            for operand in &i.operands {
                let term = match *operand {
                    Operand::Small(n) => Term::Constant(n.into()),
                    Operand::Large(n) => Term::Constant(n),
                    Operand::Variable(0) => {
                        args.push(stack.pop()?);
                        continue;
                    }
                    Operand::Variable(v) => {
                        if let Some(&id) = vars.get(&v) {
                            args.push(id);
                            continue;
                        }
                        vars.insert(v, terms.len());
                        if v < 16 {
                            Term::Local(v)
                        } else {
                            Term::Global(v - 16)
                        }
                    }
                };
                args.push(terms.len());
                terms.push(term);
            }
            offset += 1;
            let (dest, value) = if op == "store" {
                let [Operand::Small(v), _] = i.operands[..] else {
                    break;
                };
                if v == 0 {
                    break;
                }
                (Some(v), args[1])
            } else {
                terms.push(Term::Apply(op.into(), args));
                (i.store, terms.len() - 1)
            };
            match dest {
                Some(0) => stack.push(value),
                Some(v) => {
                    vars.insert(v, value);
                    if v >= 16 {
                        effects.push((pc, Effect::Write(v - 16, value), offset));
                        offset += 1;
                    }
                }
                None => {}
            }
            if let Some(branch) = &i.branch {
                effects.push((pc, Effect::Branch(branch.when, value), offset));
                offset += 1;
            }
            if i.next <= pc {
                break;
            }
            pc = i.next;
        }
        (!effects.is_empty()).then_some(Self { terms, effects })
    }

    pub(super) fn forecast(&self, state: &mut State) -> Result<()> {
        let mut values = vec![];
        let mut next = 0;
        for &(pc, ref effect, offset) in &self.effects {
            let end = match *effect {
                Effect::Write(_, n) | Effect::Branch(_, n) => n,
            };
            while next <= end {
                let value = match &self.terms[next] {
                    Term::Constant(n) => *n,
                    Term::Local(v) => state.get(*v, false)?,
                    Term::Global(v) => state.get(v + 16, false)?,
                    Term::Apply(op, inputs) => {
                        let mut args = [0; 4];
                        for (a, &id) in args.iter_mut().zip(inputs) {
                            *a = values[id]
                        }
                        pure(op, inputs.len()).expect("compiled operator")(&args[..inputs.len()])?
                    }
                };
                values.push(value);
                next += 1;
            }
            let event = match *effect {
                Effect::Write(g, n) => {
                    Event::Write(state.globals + 2 * usize::from(g), 2, values[n])
                }
                Effect::Branch(when, n) => Event::Branch((values[n] != 0) == when),
            };
            let taken = event == Event::Branch(true);
            state
                .forecasts
                .push((state.mem.events.len() + offset, pc, event));
            if taken {
                break;
            }
        }
        Ok(())
    }
}

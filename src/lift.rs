//! Symbolic V3 transitions over instruction-entry state.
use crate::Vm;
use encrusted_heart::instruction::{Instruction, Opcode::*, Operand};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn slot(n: u8) -> Value {
    match n {
        0 => json!("top"),
        1..=15 => json!({"local":n-1}),
        _ => json!({"global":n-16}),
    }
}

fn transition(i: &Instruction, pending: &mut Vec<usize>, story: &[u8]) -> Value {
    let mut pops = 0;
    let args = i
        .operands
        .iter()
        .map(|o| match *o {
            Operand::Variable(0) => {
                pops += 1;
                json!({"stack_depth":pops-1})
            }
            Operand::Variable(v) => slot(v),
            Operand::Small(x) => json!(x),
            Operand::Large(x) => json!(x),
        })
        .collect::<Vec<_>>();
    let op = Instruction::name(i.opcode, 3);
    let mut t = json!({"op":op,"pop":pops});
    let expr = json!([op, args]);
    let mut result = expr.clone();
    match i.opcode {
        VAR_224 if args[0] == 0 => result = json!(0),
        VAR_224 => {
            let v = i.store.unwrap();
            let dest = if v == 0 { json!("push") } else { slot(v) };
            let mut call = json!({"packed":args[0],"arguments":&args[1..],"destination":dest});
            if let Some(addr) = args[0].as_u64() {
                let base = addr as usize * 2;
                let entry = entry_pc(story, base);
                let locals = story[base + 1..entry]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(idx, bytes)| {
                        args.get(idx + 1)
                            .cloned()
                            .unwrap_or_else(|| json!(u16::from_be_bytes(*bytes)))
                    })
                    .collect::<Vec<_>>();
                call["routine"] = json!(base);
                call["entry"] = json!(entry);
                call["locals"] = json!(locals);
            }
            t["call"] = call;
            pending.push(i.next);
            t["next"] = json!(i.next);
            return t;
        }
        OP0_176 | OP0_177 | OP1_139 | OP0_184 => {
            t["return"] = match i.opcode {
                OP0_176 => json!(1),
                OP0_177 => json!(0),
                OP0_184 => json!("top"),
                _ => args[0].clone(),
            };
            return t;
        }
        OP1_140 if args[0].is_number() => {
            let offset = args[0].as_u64().unwrap() as i16;
            let target = i.next.wrapping_add_signed(isize::from(offset) - 2);
            pending.push(target);
            t["next"] = json!(target);
            return t;
        }
        OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13 | OP1_142 => {
            let var = args[0]
                .as_u64()
                .map_or_else(|| json!({"indirect":args[0]}), |n| slot(n as u8));
            if i.opcode == OP1_142 {
                result = var;
            } else if i.opcode == OP2_13 {
                t["assign"] = json!([var, args[1]]);
            } else {
                let up = matches!(i.opcode, OP1_133 | OP2_5);
                let delta = if up { 1 } else { -1 };
                let updated = json!(["add16", [var, delta]]);
                t["assign"] = json!([var, updated]);
                if i.branch.is_some() {
                    let test = if up { "signed_gt" } else { "signed_lt" };
                    result = json!([test, [updated, args[1]]]);
                }
            }
        }
        OP2_11 | OP2_12 | OP2_14 | OP1_137 | VAR_225 | VAR_226 | VAR_227 | VAR_232 | OP0_185 => {
            t["effect"] = expr
        }
        OP2_1 | OP2_2 | OP2_3 | OP2_6 | OP2_7 | OP2_8 | OP2_9 | OP2_10 | OP2_15 | OP2_16
        | OP2_17 | OP2_18 | OP2_19 | OP2_20 | OP2_21 | OP2_22 | OP1_128 | OP1_129 | OP1_130
        | OP1_131 | OP1_132 | OP1_143 | OP0_180 => {}
        _ => {
            t["boundary"] = expr;
            return t;
        }
    }
    if let Some(v) = i.store {
        let dest = if v == 0 { json!("push") } else { slot(v) };
        t["assign"] = json!([dest, result]);
    }
    if let Some(b) = &i.branch {
        let target = match b.address {
            Some(addr) => {
                pending.push(addr);
                json!(addr)
            }
            None => json!({"return":b.returns}),
        };
        t["branch"] = json!({"value":result,"nonzero":b.condition==1,"target":target});
    }
    pending.push(i.next);
    t["next"] = json!(i.next);
    t
}

fn entry_pc(story: &[u8], routine: usize) -> usize {
    routine + 1 + 2 * usize::from(story[routine])
}

#[derive(Default, Clone)]
struct Effects {
    globals: BTreeSet<u64>,
    moves: BTreeSet<usize>,
    unknown: BTreeSet<usize>,
}

impl Effects {
    fn extend(&mut self, callee: &Self) -> bool {
        let size = |v: &Self| v.globals.len() + v.moves.len() + v.unknown.len();
        let before = size(self);
        self.globals.extend(&callee.globals);
        self.moves.extend(&callee.moves);
        self.unknown.extend(&callee.unknown);
        size(self) != before
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Global(u8),
    Object(u8),
}

pub struct Analysis {
    entries: Vec<usize>,
    code: BTreeMap<usize, Value>,
    callees: BTreeMap<usize, BTreeSet<usize>>,
    effects: BTreeMap<usize, Effects>,
    inserts: BTreeMap<usize, (u8, Destination)>,
}

impl Analysis {
    pub fn insertions(&self, handler: usize) -> impl Iterator<Item = (u8, Destination)> + '_ {
        self.effects[&handler]
            .moves
            .iter()
            .filter_map(|pc| self.inserts.get(pc).copied())
    }

    pub fn report(&self) -> Value {
        let summaries=self.effects.iter().map(|(base,e)| {
            (*base,json!({"callees":self.callees[base],"globals":e.globals,"moves":e.moves,"unknown":e.unknown}))
        }).collect::<BTreeMap<_,_>>();
        json!({"entries":self.entries,"transitions":self.code,"summaries":summaries})
    }
}

pub fn analyze(vm: &Vm, story: &[u8], handlers: &[usize]) -> Analysis {
    let mut inserts = BTreeMap::new();
    let entries = handlers
        .iter()
        .map(|&r| entry_pc(story, r))
        .collect::<Vec<_>>();
    let mut pending = handlers.to_vec();
    let mut code = BTreeMap::new();
    let mut callers = BTreeMap::<usize, BTreeSet<usize>>::new();
    let mut callees = BTreeMap::new();
    let mut effects = BTreeMap::<usize, Effects>::new();
    while let Some(base) = pending.pop() {
        if effects.contains_key(&base) {
            continue;
        }
        let summary = effects.entry(base).or_default();
        let mut seen = BTreeSet::new();
        let mut direct = BTreeSet::new();
        let mut work = vec![entry_pc(story, base)];
        while let Some(pc) = work.pop() {
            if !seen.insert(pc) {
                continue;
            }
            let i = vm.decode_instruction(pc);
            if let (OP2_14, [Operand::Variable(a), target]) = (i.opcode, i.operands.as_slice())
                && *a >= 16
            {
                let dest = match *target {
                    Operand::Variable(b) if b >= 16 => Some(Destination::Global(b - 16)),
                    Operand::Small(b) => Some(Destination::Object(b)),
                    Operand::Large(b) => u8::try_from(b).ok().map(Destination::Object),
                    _ => None,
                };
                if let Some(dest) = dest {
                    inserts.insert(pc, (*a - 16, dest));
                }
            }
            let t = transition(&i, &mut work, story);
            if let Some(call) = t.get("call") {
                if let Some(target) = call["routine"].as_u64() {
                    let target = target as usize;
                    direct.insert(target);
                    callers.entry(target).or_default().insert(base);
                    pending.push(target);
                } else {
                    summary.unknown.insert(pc);
                }
            }
            if matches!(i.opcode, OP2_14 | OP1_137) {
                summary.moves.insert(pc);
            }
            for dest in [&t["assign"][0], &t["call"]["destination"]] {
                if let Some(id) = dest["global"].as_u64() {
                    summary.globals.insert(id);
                }
                if dest.get("indirect").is_some() {
                    summary.unknown.insert(pc);
                }
            }
            if t.get("boundary").is_some() || matches!(i.opcode, VAR_225 | VAR_226 | VAR_227) {
                summary.unknown.insert(pc);
            }
            code.insert(pc, t);
        }
        callees.insert(base, direct);
    }
    let mut queue = effects.keys().copied().collect::<VecDeque<_>>();
    let mut queued = effects.keys().copied().collect::<BTreeSet<_>>();
    while let Some(target) = queue.pop_front() {
        queued.remove(&target);
        let delta = effects[&target].clone();
        for &parent in callers.get(&target).into_iter().flatten() {
            if effects.get_mut(&parent).unwrap().extend(&delta) && queued.insert(parent) {
                queue.push_back(parent);
            }
        }
    }
    Analysis {
        entries,
        code,
        callees,
        effects,
        inserts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatch_graphs() {
        for game in ["zork1", "suspended"] {
            let s = std::fs::read(format!("target/{game}.z3")).unwrap();
            let vm = crate::machine(&s, 1);
            let t = crate::syntax::parse(&s, vm.entries()).unwrap();
            let graph = analyze(&vm, &s, &t.actions).report();
            let code = graph["transitions"].as_object().unwrap();
            assert!(code.values().any(|v| v["branch"].is_object()));
            assert!(code.values().any(|v| v["effect"].is_array()));
            assert!(code.values().any(|v| v["boundary"].is_array()));
            assert!(graph["summaries"].as_object().unwrap().len() > t.actions.len());
            for v in code.values() {
                for target in [&v["next"], &v["branch"]["target"]] {
                    if let Some(addr) = target.as_u64() {
                        assert!(code.contains_key(&addr.to_string()));
                    }
                }
            }
        }
    }
    #[test]
    fn recursive_calls_and_unknown_target() {
        let mut s = std::fs::read("target/timed.z3").unwrap();
        let a = s.len();
        let b = a + 8;
        let [ah, al] = ((a / 2) as u16).to_be_bytes();
        let [bh, bl] = ((b / 2) as u16).to_be_bytes();
        s.extend([0, 0xe0, 0x1f, bh, bl, 42, 17, 0xb0]);
        s.extend([
            2, 0, 3, 0, 4, 0xe0, 0x3f, ah, al, 0, 0x0e, 3, 4, 0xe0, 0xbf, 1, 18, 0xb1,
        ]);
        let vm = crate::machine(&s, 1);
        let r = analyze(&vm, &s, &[a]).report();
        let call = &r["transitions"][(a + 1).to_string()]["call"];
        assert_eq!(call["locals"], json!([42, 4]));
        assert_eq!(call["destination"], json!({"global":1}));
        assert_eq!(call["entry"], b + 5);
        for base in [a, b] {
            let row = &r["summaries"][base.to_string()];
            assert_eq!(row["globals"], json!([1, 2]));
            assert_eq!(row["moves"], json!([b + 10]));
            assert_eq!(row["unknown"], json!([b + 13]));
        }
    }
    #[test]
    fn checked_global() {
        let mut s = std::fs::read("target/timed.z3").unwrap();
        let addr = s.len();
        s.extend([0x05, 18, 7, 0x41]);
        let vm = crate::machine(&s, 1);
        let t = transition(&vm.decode_instruction(addr), &mut Vec::new(), &s);
        assert_eq!(
            t["assign"],
            json!([{"global":2},["add16",[{"global":2},1]]])
        );
        assert_eq!(t["branch"]["value"][1][0], t["assign"][1]);
        assert_eq!(t["branch"]["nonzero"], false);
        assert_eq!(t["branch"]["target"]["return"], 1);
    }
}

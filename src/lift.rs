//! Symbolic V3 transitions over instruction-entry state.
use crate::Vm;
use encrusted_heart::instruction::{Instruction, Opcode::*, Operand};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn slot(n: u8) -> Value {
    match n {
        0 => json!("top"),
        1..=15 => json!({"local":n-1}),
        _ => json!({"global":n-16}),
    }
}

fn transition(i: &Instruction, pending: &mut Vec<usize>) -> Value {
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

pub fn report(vm: &Vm, story: &[u8], handlers: &[usize]) -> Value {
    let entries = handlers
        .iter()
        .map(|&pc| pc + 1 + 2 * usize::from(story[pc]))
        .collect::<Vec<_>>();
    let mut pending = entries.clone();
    let mut code = BTreeMap::new();
    while let Some(pc) = pending.pop() {
        code.entry(pc)
            .or_insert_with(|| transition(&vm.decode_instruction(pc), &mut pending));
    }
    json!({"entries":entries,"transitions":code})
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
            let graph = report(&vm, &s, &t.actions);
            let code = graph["transitions"].as_object().unwrap();
            assert!(code.values().any(|v| v["branch"].is_object()));
            assert!(code.values().any(|v| v["effect"].is_array()));
            assert!(code.values().any(|v| v["boundary"].is_array()));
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
    fn checked_global() {
        let mut s = std::fs::read("target/timed.z3").unwrap();
        let addr = s.len();
        s.extend([0x05, 18, 7, 0x41]);
        let vm = crate::machine(&s, 1);
        let t = transition(&vm.decode_instruction(addr), &mut Vec::new());
        assert_eq!(
            t["assign"],
            json!([{"global":2},["add16",[{"global":2},1]]])
        );
        assert_eq!(t["branch"]["value"][1][0], t["assign"][1]);
        assert_eq!(t["branch"]["nonzero"], false);
        assert_eq!(t["branch"]["target"]["return"], 1);
    }
}

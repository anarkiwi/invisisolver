//! State facts shared by IR dependency reports and command grounding.
use super::{Code, flag, guards, literal, rows};
use serde_json::Value;
use std::collections::BTreeSet;

fn global(code: &Code, test: &Value) -> Option<u64> {
    let variable = test["operands"][0]["variable"].as_u64()?;
    if !(16..=255).contains(&variable)
        || ["direct", "indirect", "actor", "action"]
            .iter()
            .any(|k| rows(&code.dispatcher[*k]).iter().any(|n| *n == variable))
    {
        return None;
    }
    if let Some(origins) = test["origins"][0].as_array()
        && !matches!(&origins[..],[v] if v["variable"]==variable)
    {
        return None;
    }
    Some(variable - 16)
}

fn guard(code: &Code, test: &Value, when: bool) -> Option<String> {
    let args = rows(&test["operands"]);
    let constant = |i: usize| literal(args.get(i)?);
    let object = |i: usize| constant(i).filter(|v| *v > 0);
    match test["op"].as_str()? {
        "test_attr" => Some(flag(object(0)?, constant(1)?, when)),
        "jin" if when => Some(format!("in=#{}:#{}", object(0)?, object(1)?)),
        op @ ("jz" | "je" | "jl" | "jg") => {
            let slot = global(code, test)?;
            let value = if op == "jz" {
                0
            } else {
                if args.len() != 2 {
                    return None;
                }
                u16::try_from(constant(1)?).ok()? as i16
            };
            let cmp = match (op, when) {
                ("jl", true) => "<",
                ("jl", false) => ">=",
                ("jg", true) => ">",
                ("jg", false) => "<=",
                (_, true) => "=",
                (_, false) => "!=",
            };
            Some(format!("global:{slot}{cmp}{value}"))
        }
        _ => None,
    }
}

pub(super) fn requirements(code: &Code, body: &[Value], site: &Value) -> Vec<String> {
    guards(body, site)
        .filter_map(|(test, when)| guard(code, test, when))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn effect(e: &Value) -> Option<String> {
    let id = literal(&e["object"]).filter(|&v| v != 0);
    match e["kind"].as_str()? {
        "variable" => Some(format!(
            "global:{}={}",
            u8::try_from(literal(&e["variable"])?)
                .ok()?
                .checked_sub(16)?,
            literal(&e["value"])? as u16 as i16
        )),
        "attribute" => Some(flag(id?, literal(&e["attribute"])?, e["value"].as_bool()?)),
        "property" => Some(format!(
            "property:#{}:{}={}",
            id?,
            literal(&e["property"])?,
            literal(&e["value"])? as u16 as i16
        )),
        "move" => Some(match literal(&e["parent"])? {
            0 => format!("out=#{}", id?),
            p => format!("in=#{}:#{p}", id?),
        }),
        _ => None,
    }
}

//! Resolve transfer operands together on each incoming edge.
use super::*;

fn symbolic(value: &Value) -> Option<Term> {
    value["constant"]
        .as_u64()
        .map(Constant)
        .or_else(|| value["variable"].as_u64().filter(|&v| v != 0).map(Variable))
}

fn expression<'a>(frame: &contexts::Frame<'a>, ins: &Value) -> Option<&'a Value> {
    frame.expressions.iter().find(|e| e["pc"] == ins["pc"])
}

pub(super) fn parent(frame: &contexts::Frame, test: &Value) -> Option<u64> {
    let cursor = expression(frame, test)?["operands"][0]["item"].as_u64()?;
    frame.traversals.iter().find(|t| t["sibling"] == cursor)?["owner"]["constant"].as_u64()
}

pub(super) fn step(effect: &Value) -> Option<(u8, i16)> {
    if effect["kind"] != "adjust" {
        return None;
    }
    let slot = u8::try_from(literal(&effect["variable"])?)
        .ok()?
        .checked_sub(16)?;
    let delta = effect["delta"].as_i64()?;
    matches!(delta, 1 | -1).then_some((slot, delta as i16))
}

pub(super) fn adjustment(body: &[Value], test: &Value) -> Option<(u8, i16)> {
    let [o] = rows(&test["origins"][0]) else {
        return None;
    };
    let source = o["result"].as_u64()?;
    let ins = body.iter().find(|i| i["pc"] == source)?;
    rows(&ins["effects"]).iter().find_map(step)
}

impl<'a> Index<'a> {
    pub(super) fn moves(
        &mut self,
        r: u64,
        ins: &'a Value,
        site: &'a Value,
        operand: impl Fn(usize) -> Option<Term>,
    ) {
        let expr = expression(&self.frames[&r], ins);
        let mut record = |edge: &'a Value, src, dst| match (src, dst) {
            (Some(source), Some(Constant(n))) => {
                self.transfers.entry(n).or_default().push((r, edge, source))
            }
            (Some(Constant(n)), Some(var @ Variable(_))) => {
                self.destinations.entry(n).or_default().push((r, edge, var))
            }
            _ => {}
        };
        if ins["op"] == "remove_obj" {
            if let Some(source @ Constant(_)) = operand(0) {
                record(site, Some(source), Some(Constant(0)));
            }
            return;
        }
        if let Some(expr) = expr
            && !rows(&expr["alternatives"]).is_empty()
        {
            for row in rows(&expr["alternatives"]) {
                if let Some(edge) = rows(&ins["origin_paths"])
                    .iter()
                    .find(|p| p["join"] == row["join"] && p["incoming"] == row["incoming"])
                {
                    let arg = |i: usize| {
                        symbolic(&row["operands"][i])
                            .or_else(|| symbolic(&edge["origins"][i]))
                            .or_else(|| operand(i))
                    };
                    record(edge, arg(0), arg(1));
                }
            }
        } else {
            record(site, operand(0), operand(1));
        }
    }
}

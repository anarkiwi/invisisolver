//! Each command, call and write belongs to an effect context, even when
//! several contexts share the same instruction addresses.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Frame<'a> {
    routine: u64,
    pub(super) body: &'a [Value],
    pub(super) expressions: &'a [Value],
    pub(super) traversals: &'a [Value],
    args: &'a [Value],
    defaults: &'a [Value],
}

impl Frame<'_> {
    fn local(&self, v: u64) -> Option<u64> {
        if !(1..16).contains(&v) {
            return None;
        }
        let i = v as usize - 1;
        self.args.get(i).or_else(|| self.defaults.get(i))?.as_u64()
    }

    pub(super) fn specialize(&self, path: &mut Path) -> bool {
        if path
            .bound
            .iter()
            .any(|(&v, &n)| self.local(v).is_some_and(|k| k != n))
            || path
                .tests
                .iter()
                .any(|(v, w, ns)| self.local(*v).is_some_and(|n| ns.contains(&n) != *w))
        {
            return false;
        }
        path.bound.retain(|&v, _| self.local(v).is_none());
        path.tests.retain(|(v, _, _)| self.local(*v).is_none());
        if !path.flags.is_empty() {
            path.flags = path
                .flags
                .iter()
                .map(|&(s, b, w)| {
                    let source = match s {
                        Variable(v) => self.local(v).map(Constant).unwrap_or(s),
                        _ => s,
                    };
                    (source, b, w)
                })
                .collect();
        }
        true
    }
}

fn instruction<'a>(body: &'a [Value], pc: &Value) -> Option<&'a Value> {
    let pc = pc.as_u64()?;
    body.binary_search_by_key(&pc, |i| i["pc"].as_u64().unwrap_or_default())
        .ok()
        .map(|i| &body[i])
}

type Fields = HashMap<(u64, u64), u64>;

impl<'a> Index<'a> {
    pub(super) fn new(code: &Code<'a>, vm: &Vm, paths: &'a Value, blocked: &BTreeSet<u64>) -> Self {
        let mut index = Self::default();
        let mut fields = Fields::new();
        for obj in rows(&code.ir["objects"]) {
            let Some(id) = obj["id"].as_u64() else {
                continue;
            };
            if let Some(noun) = handlers::phrase(code.ir, id) {
                index.nouns.insert(id, noun);
            }
            for f in rows(&obj["fields"]) {
                if let (Some(p), Some(r)) =
                    (f["property"].as_u64(), f["candidate_routine"].as_u64())
                {
                    fields.insert((id, p), r);
                }
            }
        }
        for row in rows(&code.ir["syntax"]["alternatives"]) {
            if let Some(action) = row["action"].as_u64() {
                index.actions.entry(action).or_default().push(row);
            }
        }
        let routines: HashMap<_, _> = rows(&code.ir["routines"])
            .iter()
            .filter_map(|r| Some((r["id"].as_u64()?, r)))
            .collect();
        let contexts = rows(&paths["contexts"]);
        for (id, ctx) in contexts.iter().enumerate() {
            let Some(routine) = ctx["routine"].as_u64() else {
                continue;
            };
            let Some(&body) = code.bodies.get(&routine) else {
                continue;
            };
            if code.dispatcher["routine"] == routine {
                continue;
            }
            index.frames.insert(
                id as u64,
                Frame {
                    routine,
                    body,
                    args: rows(&ctx["arguments"]),
                    defaults: rows(&routines[&routine]["locals"]),
                    expressions: rows(&routines[&routine]["guard_expressions"]),
                    traversals: rows(&routines[&routine]["traversals"]),
                },
            );
        }
        for root in rows(&paths["roots"]) {
            index.root(code, root, &fields);
        }
        for (id, ctx) in contexts.iter().enumerate() {
            let id = id as u64;
            let Some(frame) = index.frames.get(&id).copied() else {
                continue;
            };
            for site in rows(&ctx["sites"]) {
                let Some(ins) = instruction(frame.body, &site["pc"]) else {
                    continue;
                };
                if site["pc"].as_u64().is_some_and(|pc| blocked.contains(&pc)) {
                    continue;
                }
                index.record(code, vm, id, ins, site);
                if ins["call"].is_object() && ins["call"]["callback"] != true {
                    index.link(id, ins, site, &fields);
                }
            }
        }
        index
    }

    fn root(&mut self, code: &Code, root: &Value, fields: &Fields) -> Option<()> {
        let id = root["context"].as_u64()?;
        let frame = self.frames.get(&id)?;
        let pc = root["stage"].as_u64()?;
        let stage = rows(&code.dispatcher["stages"])
            .iter()
            .find(|s| s["pc"] == pc)?;
        let read = root["read"].as_u64()?;
        let source = rows(&stage["sources"]).iter().find(|s| s["read"] == read)?;
        let phase = source["phase"].as_str()?;
        let handler = if let Some(arg) = source["argument"].as_u64() {
            let call = instruction(
                code.bodies.get(&code.dispatcher["routine"].as_u64()?)?,
                &root["stage"],
            )?;
            if !rows(&call["call"]["targets"])
                .iter()
                .any(|r| *r == frame.routine)
            {
                return None;
            }
            frame
                .args
                .get(arg.checked_sub(1)? as usize)?
                .as_u64()?
                .checked_mul(2)?
        } else {
            frame.routine
        };
        match (root["action"].as_u64(), root["receiver"].as_u64(), phase) {
            (Some(a), None, "default" | "preaction") => {
                let field = if phase == "default" {
                    "handler"
                } else {
                    "preaction"
                };
                for &row in self.actions.get(&a)? {
                    if row[field]["address"] == handler {
                        self.handlers.entry(id).or_default().push(row);
                    }
                }
            }
            (None, Some(obj), "direct" | "indirect" | "actor" | "room") => {
                if *fields.get(&(obj, source["property"].as_u64()?))? != handler {
                    return None;
                }
                let var = if phase == "room" {
                    role(code.dispatcher, phase).unwrap_or(16)
                } else {
                    role(code.dispatcher, phase)?
                };
                self.receivers.entry(id).or_default().push((var, obj));
            }
            _ => return None,
        }
        Some(())
    }

    fn link(&mut self, caller: u64, ins: &'a Value, site: &'a Value, fields: &Fields) {
        let body = self.frames[&caller].body;
        let mut add = |id: u64, receiver| {
            let Some(child) = self.frames.get(&id) else {
                return;
            };
            for (i, arg) in child.args.iter().enumerate() {
                if let (Some(a), Some(b)) = (arg.as_u64(), site["operands"][i + 1].as_u64())
                    && a != b
                {
                    return;
                }
            }
            self.callers.entry(id).or_default().push(Edge {
                caller,
                site: ins,
                context_site: site,
                receiver,
            });
        };
        for id in rows(&site["callees"]).iter().filter_map(Value::as_u64) {
            add(id, None);
        }
        let prop = &site["property_call"];
        let Some(read) = instruction(body, &prop["read"]) else {
            return;
        };
        let (Some(p), Some(source)) = (prop["property"].as_u64(), term(read, 0)) else {
            return;
        };
        if read["op"] != "get_prop" || literal(&read["operands"][1]) != Some(p) {
            return;
        }
        for candidate in rows(&prop["candidates"]) {
            if let (Some(obj), Some(id)) = (
                candidate["receiver"].as_u64(),
                candidate["context"].as_u64(),
            ) && let Some(child) = self.frames.get(&id)
                && fields.get(&(obj, p)) == Some(&child.routine)
            {
                add(id, Some((source, obj)));
            }
        }
    }
}

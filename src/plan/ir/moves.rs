//! Resolve object moves backwards through operand origins and concrete call sites.
use super::{Code, facts, guards, literal, rows};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Source {
    Object(u64),
    Argument(usize),
    Room,
}

#[derive(Clone, Copy)]
struct Arm<'a> {
    site: &'a Value,
    edge: Option<&'a Value>,
}

fn arms(site: &Value) -> impl Iterator<Item = Arm<'_>> {
    let paths = rows(&site["origin_paths"]);
    paths
        .iter()
        .map(Some)
        .chain(paths.is_empty().then_some(None))
        .map(|edge| Arm { site, edge })
}

impl Arm<'_> {
    fn requires(&self, code: &Code, body: &[Value]) -> Vec<String> {
        let mut facts = facts::requirements(code, body, self.site);
        if let Some(edge) = self.edge {
            facts.extend(facts::requirements(code, body, edge));
        }
        facts
    }

    fn sources(&self, body: &[Value], i: usize) -> BTreeSet<Source> {
        let site = self.site;
        if self.edge.is_some_and(|edge| edge["origins"][i].is_null()) {
            return BTreeSet::new();
        }
        if let Some(id) = literal(&site["operands"][i]) {
            return BTreeSet::from([Source::Object(id)]);
        }
        let origins = self.edge.map_or_else(
            || rows(&site["origins"][i]),
            |edge| std::slice::from_ref(&edge["origins"][i]),
        );
        origins
            .iter()
            .filter_map(|origin| {
                if let Some(id) = origin["constant"].as_u64() {
                    return Some(Source::Object(id));
                }
                let var = origin["variable"].as_u64()?;
                if let Some(value) = guards(body, site)
                    .chain(self.edge.into_iter().flat_map(|e| guards(body, e)))
                    .find_map(|(test, when)| {
                        (when
                            && test["op"] == "je"
                            && rows(&test["operands"]).len() == 2
                            && matches!(rows(&test["origins"][0]), [v] if v["variable"]==var))
                        .then(|| literal(&test["operands"][1]))
                        .flatten()
                    })
                {
                    return Some(Source::Object(value));
                }
                match var {
                    arg @ 1..=15 => Some(Source::Argument(arg as usize)),
                    16 => Some(Source::Room),
                    _ => None,
                }
            })
            .collect()
    }
}

#[derive(Default)]
struct Context<'a> {
    callers: Vec<(u64, Arm<'a>)>,
    rooms: BTreeSet<u64>,
}

pub(super) struct Index<'a>(HashMap<u64, Context<'a>>);

impl<'a> Index<'a> {
    pub(super) fn new(code: &Code<'a>) -> Self {
        let mut index = HashMap::<u64, Context>::new();
        for r in rows(&code.ir["routines"]) {
            let Some(id) = r["id"].as_u64() else { continue };
            for site in rows(&r["instructions"]) {
                if let [target] = rows(&site["call"]["targets"])
                    && let Some(target) = target.as_u64()
                    && site["call"]["callback"] != true
                {
                    index
                        .entry(target)
                        .or_default()
                        .callers
                        .extend(arms(site).map(|a| (id, a)));
                }
            }
        }
        if code.ir["version"] == 3 {
            let rooms = rows(&code.ir["exits"]["exits"])
                .iter()
                .filter_map(|e| e["object"].as_u64())
                .collect::<BTreeSet<_>>();
            let properties = rows(&code.dispatcher["stages"])
                .iter()
                .flat_map(|s| rows(&s["sources"]))
                .filter(|s| s["phase"] == "room")
                .filter_map(|s| s["property"].as_u64())
                .collect::<BTreeSet<_>>();
            for obj in rows(&code.ir["objects"]) {
                let Some(room) = obj["id"].as_u64().filter(|n| rooms.contains(n)) else {
                    continue;
                };
                for field in rows(&obj["fields"]) {
                    if field["property"]
                        .as_u64()
                        .is_some_and(|p| properties.contains(&p))
                        && let Some(id) = field["candidate_routine"].as_u64()
                    {
                        index.entry(id).or_default().rooms.insert(room);
                    }
                }
            }
        }
        Self(index)
    }

    pub(super) fn derive(&self, code: &Code, routine: u64, site: &Value, out: &mut Vec<Value>) {
        if !matches!(site["op"].as_str(), Some("remove_obj" | "insert_obj")) {
            return;
        }
        for arm in arms(site) {
            self.derive_arm(code, routine, arm, out);
        }
    }

    fn derive_arm(&self, code: &Code, routine: u64, arm: Arm, out: &mut Vec<Value>) {
        let site = arm.site;
        let parents = match site["op"].as_str() {
            Some("remove_obj") => BTreeSet::from([Source::Object(0)]),
            Some("insert_obj") => arm.sources(code.bodies[&routine], 1),
            _ => return,
        };
        let mut stack = vec![];
        let objects = arm.sources(code.bodies[&routine], 0);
        if objects.len() > 1 && parents.len() > 1 {
            return;
        }
        for item in objects {
            for &parent in &parents {
                stack.push((routine, item, parent, Vec::<(u64, Arm)>::new(), None));
            }
        }
        let mut seen = BTreeSet::new();
        while let Some((id, item, parent, path, scope)) = stack.pop() {
            use Source::*;
            let context = self.0.get(&id);
            if let (Object(item), Object(parent)) = (item, parent) {
                if item == 0
                    || (parent == 0 && site["op"] != "remove_obj")
                    || item == parent
                    || super::object(code.ir, item).is_none()
                    || parent != 0 && super::object(code.ir, parent).is_none()
                {
                    continue;
                }
                let mut requires = arm.requires(code, code.bodies[&routine]);
                if let Some(room) = scope {
                    requires.push(format!("global:0={room}"));
                }
                let mut calls = vec![];
                for (caller, call) in path.iter().rev() {
                    requires.extend(call.requires(code, code.bodies[caller]));
                    calls.push(json!([caller, call.site["pc"]]));
                }
                requires.sort();
                requires.dedup();
                let effect = if parent == 0 {
                    format!("out=#{item}")
                } else {
                    format!("in=#{item}:#{parent}")
                };
                out.push(json!({"routine":routine,"pc":site["pc"],"calls":calls,"requires":requires,"effects":[effect]}));
                continue;
            }
            let Some(ctx) = context else { continue };
            if item == Room || parent == Room {
                for &room in &ctx.rooms {
                    let bind = |v| if v == Room { Object(room) } else { v };
                    stack.push((id, bind(item), bind(parent), path.clone(), Some(room)));
                }
                continue;
            }
            for (i, &(caller, call)) in ctx.callers.iter().enumerate() {
                if item == parent || !seen.insert((id, item, parent, i)) {
                    continue;
                }
                let bind = |v| match v {
                    Argument(i) => call.sources(code.bodies[&caller], i),
                    _ => BTreeSet::from([v]),
                };
                let items = bind(item);
                let parents = bind(parent);
                if items.len() > 1 && parents.len() > 1 {
                    continue;
                }
                for &obj in &items {
                    for &dest in &parents {
                        let mut next = path.clone();
                        next.push((caller, call));
                        stack.push((caller, obj, dest, next, scope));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_forwarded_arguments_without_crossing_calls() {
        let ir = json!({"objects":[{"id":4},{"id":5},{"id":6}],
            "routines":[
              {"id":1,"instructions":[
                {"pc":9,"op":"jz","operands":[{"variable":25}]},
                {"pc":10,"call":{"targets":[2]},"operands":[{},{"small":4},{"small":5}],"guards":[{"pc":9,"when":false}]},
                {"pc":11,"call":{"targets":[2]},"operands":[{},{"small":6},{"small":4}]},
                {"pc":12,"call":{"targets":[2],"callback":true},"operands":[{},{"small":5},{"small":4}]},
                {"pc":13,"call":{"targets":[2]},"operands":[{},{"variable":1},{"small":6}],"origins":[[],[{"result":8}],[]]}]},
              {"id":2,"instructions":[
                {"pc":20,"call":{"targets":[3]},"origins":[[],[{"variable":2}],[{"variable":1}]]},
                {"pc":21,"call":{"targets":[2]},"origins":[[],[{"variable":1}],[{"variable":2}]]}]},
              {"id":3,"instructions":[{"pc":30,"op":"insert_obj","origins":[[{"variable":1}],[{"variable":2}]]}]}]});
        let code = Code {
            ir: &ir,
            dispatcher: &Value::Null,
            bodies: rows(&ir["routines"])
                .iter()
                .map(|r| (r["id"].as_u64().unwrap(), rows(&r["instructions"])))
                .collect(),
        };
        let mut out = vec![];
        Index::new(&code).derive(&code, 3, &code.bodies[&3][0], &mut out);
        assert_eq!(out.len(), 2);
        let first = out.iter().find(|r| r["effects"][0] == "in=#5:#4").unwrap();
        assert_eq!(first["requires"], json!(["global:9!=0"]));
        assert_eq!(first["calls"], json!([[1, 10], [2, 20]]));
        assert!(
            out.iter()
                .any(|r| r["effects"][0] == "in=#4:#6" && r["requires"] == json!([]))
        );
    }

    #[test]
    fn a_dominating_equality_only_binds_the_same_origin() {
        let body = json!([{"pc":1,"op":"je","operands":[{"variable":16},{"small":7}],"origins":[[{"variable":16}]]}]);
        let mut site = json!({"guards":[{"pc":1,"when":true}],"origins":[[{"variable":16}]]});
        assert_eq!(
            arms(&site).next().unwrap().sources(rows(&body), 0),
            BTreeSet::from([Source::Object(7)])
        );
        site["guards"][0]["when"] = json!(false);
        assert_eq!(
            arms(&site).next().unwrap().sources(rows(&body), 0),
            BTreeSet::from([Source::Room])
        );
        site["guards"][0]["when"] = json!(true);
        site["origins"][0] = json!([{"result":2}]);
        assert!(
            arms(&site)
                .next()
                .unwrap()
                .sources(rows(&body), 0)
                .is_empty()
        );
    }

    #[test]
    fn correlated_transfers_keep_edge_guards_and_unknowns() {
        let ir = json!({"objects":[{"id":4},{"id":5},{"id":6}],"routines":[
            {"id":1,"instructions":[
                {"pc":1,"op":"jz","operands":[{"variable":19}]},
                {"pc":2,"call":{"targets":[2]},"origins":[[],[{"constant":4},{"constant":6}],[{"constant":4},{"constant":5}]],
                    "origin_paths":[
                        {"guards":[{"pc":1,"when":true}],"origins":[null,{"constant":4},{"constant":5}]},
                        {"guards":[{"pc":1,"when":false}],"origins":[null,{"constant":6},{"constant":4}]},
                        {"origins":[null,null,{"constant":6}]}]}]},
            {"id":2,"instructions":[{"op":"insert_obj","pc":7,"origins":[[{"variable":1}],[{"variable":2}]]}]}
        ]});
        let code = Code {
            ir: &ir,
            dispatcher: &Value::Null,
            bodies: HashMap::from([
                (1, rows(&ir["routines"][0]["instructions"])),
                (2, rows(&ir["routines"][1]["instructions"])),
            ]),
        };
        let mut out = vec![];
        Index::new(&code).derive(&code, 2, &code.bodies[&2][0], &mut out);
        assert_eq!(out.len(), 2);
        assert!(
            out.iter()
                .any(|r| r["effects"][0] == "in=#4:#5" && r["requires"] == json!(["global:3=0"]))
        );
        assert!(
            out.iter()
                .any(|r| r["effects"][0] == "in=#6:#4" && r["requires"] == json!(["global:3!=0"]))
        );
    }

    #[test]
    fn room_scope_and_alternative_stack_origins() {
        let ir = json!({"version":3,"objects":[{"id":7},{"id":6},{"id":8,"fields":[{"property":4,"candidate_routine":1}]}],
            "exits":{"exits":[{"object":8}]}});
        let dispatcher = json!({"stages":[{"sources":[{"phase":"room","property":4}]}]});
        let code = Code {
            ir: &ir,
            dispatcher: &dispatcher,
            bodies: HashMap::from([(1, &[][..])]),
        };
        let site = json!({"op":"insert_obj","operands":[{"small":7},{"variable":0}],"origins":[[],[{"variable":16},{"constant":6}]]});
        let mut out = vec![];
        Index::new(&code).derive(&code, 1, &site, &mut out);
        assert_eq!(out.len(), 2);
        assert!(
            out.iter()
                .any(|r| r["requires"] == json!(["global:0=8"]) && r["effects"][0] == "in=#7:#8")
        );
        assert!(
            out.iter()
                .any(|r| r["requires"] == json!([]) && r["effects"][0] == "in=#7:#6")
        );
    }
}

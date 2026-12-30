//! Ground literal global stores in syntax handlers.
use super::{Rule, aliases, literal, nouns, rows};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

struct Handler<'a> {
    entry: u64,
    incoming: HashMap<u64, Vec<&'a Value>>,
}

impl<'a> Handler<'a> {
    fn new(routine: &'a Value) -> Option<Self> {
        let mut incoming = HashMap::<_, Vec<_>>::new();
        for ins in rows(&routine["instructions"]) {
            for pc in rows(&ins["successors"]) {
                incoming.entry(pc.as_u64()?).or_default().push(ins);
            }
        }
        Some(Self {
            entry: routine["entry"].as_u64()?,
            incoming,
        })
    }

    /// Every path to the store must pass a positive equality for this role.
    /// A disjunction can have several incoming edges and no single dominating test.
    fn bindings(&self, pc: u64, role: &Value) -> Option<BTreeSet<u64>> {
        let [role] = rows(role) else { return None };
        let variable = role.as_u64()?;
        let mut ids = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut pending = vec![pc];
        while let Some(target) = pending.pop() {
            if target == self.entry {
                return None;
            }
            if !seen.insert(target) {
                continue;
            }
            for ins in self.incoming.get(&target)? {
                let branch = &ins["branch"];
                let operands = rows(&ins["operands"]);
                if ins["op"] == "je"
                    && operands.len() >= 2
                    && operands[0]["variable"] == variable
                    && branch["to"] != ins["next"]
                    && (branch["to"] == target) == branch["when"].as_bool()?
                {
                    for value in &operands[1..] {
                        ids.insert(literal(value)?);
                    }
                } else {
                    pending.push(ins["pc"].as_u64()?);
                }
            }
        }
        Some(ids)
    }
}

fn phrases(
    ir: &Value,
    row: &Value,
    handler: &Handler,
    dispatcher: &Value,
    pc: u64,
) -> BTreeSet<String> {
    let actors = handler.bindings(pc, &dispatcher["actor"]);
    let mut suffixes = BTreeSet::new();
    match (row["arity"].as_u64(), rows(&row["slots"])) {
        (Some(0), []) => {
            suffixes.insert(String::new());
        }
        (Some(1), [slot]) if actors.is_some() => {
            let Some(ids) = handler.bindings(pc, &dispatcher["direct"]) else {
                return suffixes;
            };
            for noun in ids
                .into_iter()
                .filter_map(|id| nouns(ir, id).into_iter().next())
            {
                if slot["preposition"].is_null() {
                    suffixes.insert(format!(" {noun}"));
                } else {
                    for prep in aliases(slot) {
                        suffixes.insert(format!(" {prep} {noun}"));
                    }
                }
            }
        }
        _ => return suffixes,
    }
    let prefixes = match actors {
        Some(ids) => ids
            .into_iter()
            .filter_map(|id| nouns(ir, id).into_iter().next())
            .map(|noun| format!("{noun}, "))
            .collect::<BTreeSet<_>>(),
        None => BTreeSet::from([String::new()]),
    };
    let mut commands = BTreeSet::new();
    for prefix in prefixes {
        for verb in aliases(row) {
            for suffix in &suffixes {
                commands.insert(format!("{prefix}{verb}{suffix}"));
            }
        }
    }
    commands
}

pub(super) fn store(effect: &Value, dispatcher: &Value) -> Option<String> {
    if effect["kind"] != "variable" {
        return None;
    }
    let variable = literal(&effect["variable"])?;
    if !(16..=255).contains(&variable)
        || ["actor", "action", "direct", "indirect", "room"]
            .iter()
            .any(|key| rows(&dispatcher[*key]).iter().any(|v| *v == variable))
    {
        return None;
    }
    let value = u16::try_from(literal(&effect["value"])?).ok()? as i16;
    Some(format!("global:{}={value}", variable - 16))
}

pub(super) fn rules(code: &super::Code, output: &mut Vec<Rule>) {
    let ir = code.ir;
    let dispatcher = code.dispatcher;
    let routines: HashMap<_, _> = rows(&ir["routines"])
        .iter()
        .filter_map(|r| Some((r["id"].as_u64()?, r)))
        .collect();
    for row in rows(&ir["syntax"]["alternatives"]) {
        let Some(routine) = row["handler"]["address"]
            .as_u64()
            .and_then(|id| routines.get(&id))
        else {
            continue;
        };
        if !matches!(row["arity"].as_u64(), Some(0 | 1)) {
            continue;
        }
        let Some(handler) = Handler::new(routine) else {
            continue;
        };
        for ins in rows(&routine["instructions"]) {
            let Some(pc) = ins["pc"].as_u64() else {
                continue;
            };
            for effect in rows(&ins["effects"])
                .iter()
                .filter_map(|e| store(e, dispatcher))
            {
                for command in phrases(ir, row, &handler, dispatcher, pc) {
                    output.push(Rule {
                        command,
                        requires: super::facts::requirements(
                            code,
                            rows(&routine["instructions"]),
                            ins,
                        ),
                        effects: vec![effect.clone()],
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn positive_edges_bind_actor_and_alternative_objects() {
        let mut ir = json!({
            "objects":[
                {"id":1,"name":"Ada","properties":[{"data":[1,0]}]},
                {"id":2,"name":"lamp","properties":[{"data":[1,1]}]},
                {"id":3,"name":"key","properties":[{"data":[1,2]}]}
            ],
            "dictionary":[{"address":256,"text":"ada"},{"address":257,"text":"lamp"},{"address":258,"text":"key"}],
            "syntax":{"alternatives":[
                {"handler":{"address":8},"aliases":[{"text":"look"}],"arity":0,"slots":[]},
                {"handler":{"address":9},"aliases":[{"text":"aim"}],"arity":1,
                 "slots":[{"preposition":1,"aliases":[{"text":"at"}]}]}
            ]},
            "routines":[
                {"id":8,"entry":1,"instructions":[{"pc":1,"effects":[
                    {"kind":"variable","variable":{"small":1},"value":{"small":1}},
                    {"kind":"variable","variable":{"small":22},"value":{"small":1}},
                    {"kind":"variable","variable":{"small":33},"value":{"large":65535}}
                ]}]},
                {"id":9,"entry":2,"instructions":[
                    {"pc":2,"op":"je","operands":[{"variable":22},{"small":1}],
                     "next":3,"branch":{"to":7,"when":false},"successors":[3,7]},
                    {"pc":3,"op":"je","operands":[{"variable":23},{"small":2}],
                     "next":4,"branch":{"to":5,"when":true},"successors":[4,5]},
                    {"pc":4,"op":"je","operands":[{"variable":23},{"small":3}],
                     "next":5,"branch":{"to":7,"when":false},"successors":[5,7]},
                    {"pc":5,"effects":[{"kind":"variable","variable":{"small":34},"value":{"small":5}}]}
                ]}
            ]
        });
        let commands = |input: &Value, actor: Value| {
            let mut out = vec![];
            rules(
                &super::super::Code {
                    ir: input,
                    dispatcher: &json!({"actor":actor,"direct":[23]}),
                    bodies: HashMap::new(),
                },
                &mut out,
            );
            out
        };
        let out = commands(&ir, json!([22]));
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].command, "look");
        assert_eq!(out[0].effects, ["global:17=-1"]);
        assert_eq!(out[1].command, "ada, aim at key");
        assert_eq!(out[2].command, "ada, aim at lamp");
        assert_eq!(out[2].effects, ["global:18=5"]);
        assert_eq!(commands(&ir, json!([22, 24])).len(), 1);
        ir["routines"][1]["instructions"][2]["branch"]["when"] = json!(true);
        assert_eq!(commands(&ir, json!([22])).len(), 1);
    }
}

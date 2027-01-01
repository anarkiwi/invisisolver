//! Local evidence for the conditions immediately preceding an assignment.
use super::*;
use dezorkify::{Object, Operand};

fn source(n: &Node, arg: usize) -> Option<u32> {
    match n.origins.get(arg)?.as_slice() {
        [Producer::Result(pc)] => Some(*pc),
        _ => None,
    }
}

fn equal(i: Insn) -> Option<(usize, u16)> {
    if i.op != Op::Je || i.operands().len() != 2 {
        return None;
    }
    match (i.operands()[0].constant(), i.operands()[1].constant()) {
        (None, Some(v)) => Some((0, v)),
        (Some(v), None) => Some((1, v)),
        _ => None,
    }
}

fn contributions(index: &Index, objects: &[Object], story: &Story, writers: &Set) -> Vec<Value> {
    let mut terms = Vec::new();
    for &pc in writers {
        let Some(&(n, i, _)) = index.nodes.get(&pc) else {
            continue;
        };
        let args = i.operands();
        let (arg, sign) = match i.op {
            Op::Add if args[1] == Operand::Variable(SCORE) => (0, 1),
            Op::Add if args[0] == Operand::Variable(SCORE) => (1, 1),
            Op::Sub if args[0] == Operand::Variable(SCORE) => (1, -1),
            Op::Inc | Op::IncChk | Op::Dec | Op::DecChk => {
                let delta = if matches!(i.op, Op::Inc | Op::IncChk) {
                    1
                } else {
                    -1
                };
                terms.push(json!({"pc":pc,"kind":"unit","delta":delta}));
                continue;
            }
            _ => continue,
        };
        let delta = |v: u16| sign * i32::from(v as i16);
        if let Some(v) = args[arg].constant() {
            terms.push(json!({"pc":pc,"kind":"constant","delta":delta(v)}));
        } else if let Some(&(reader, load, _)) = source(n, arg).and_then(|p| index.nodes.get(&p))
            && load.op == Op::GetProp
            && let Some(key) = load.operands()[1].constant()
        {
            let receiver = load.operands()[0].constant();
            for obj in objects {
                if receiver.is_some_and(|v| v != obj.id) {
                    continue;
                }
                for field in obj.properties.iter().filter(|f| u16::from(f.id) == key) {
                    let v = match field.data.as_slice() {
                        [b] => u16::from(*b),
                        [h, l] => u16::from_be_bytes([*h, *l]),
                        _ => continue,
                    };
                    terms.push(
                        json!({"pc":pc,"kind":"property","reader":reader.pc,"object":obj.id,
                        "property":key,"address":field.address,"delta":delta(v)}),
                    );
                }
            }
        } else if let [Producer::Variable(v)] =
            n.origins.get(arg).map(Vec::as_slice).unwrap_or_default()
            && *v >= 16
        {
            let at = story.layout().globals as usize + 2 * usize::from(*v - 16);
            if let Some([h, l]) = story.bytes().get(at..at + 2) {
                terms.push(json!({"pc":pc,"kind":"global","variable":v,"delta":delta(u16::from_be_bytes([*h,*l]))}));
            }
        }
    }
    terms
}

fn placements(
    index: &Index,
    items: &[u16],
    parent: u16,
    objects: &[Object],
    moves: &BTreeMap<u32, Value>,
) -> Vec<Value> {
    let mut rows = Vec::new();
    for &item in items {
        let mut at = item;
        let mut ancestors = BTreeSet::new();
        while let Some(obj) = objects.iter().find(|o| o.id == at) {
            if obj.parent == 0 || !ancestors.insert(obj.parent) {
                break;
            }
            at = obj.parent;
        }
        let mut add = Set::new();
        let mut remove = Set::new();
        let mut bindings = Vec::new();
        for (&pc, site) in moves {
            let i = index.nodes[&pc].1;
            let args = i.operands();
            if args[0].constant().is_some_and(|x| x != item) {
                continue;
            }
            if i.op == Op::InsertObj && args[1].constant().is_none_or(|x| x == parent) {
                add.insert(pc);
                if let Some(forms) = site["forms"].as_array() {
                    for form in forms {
                        let ids = if form["reversed"] == true {
                            [parent, item]
                        } else {
                            [item, parent]
                        };
                        bindings.push(json!({"writer":pc,"action":form["action"],"syntax":form["syntax"],"direct":ids[0],"indirect":ids[1]}));
                    }
                }
            }
            if i.op == Op::RemoveObj || args[1].constant() != Some(parent) {
                remove.insert(pc);
            }
        }
        rows.push(
            json!({"object":item,"initially_inside":ancestors.contains(&parent),
            "bindings":bindings,"direct_move_candidates":add,"possible_removals":remove}),
        );
    }
    rows
}

fn predicates(
    index: &Index,
    root: u32,
    objects: &[Object],
    moves: &BTreeMap<u32, Value>,
    walks: &[Value],
    data: &Value,
) -> Vec<Value> {
    let mut result = Vec::new();
    let Some((node, _, _)) = index.nodes.get(&root) else {
        return result;
    };
    for g in &node.guards {
        let Some(&(test, i, _)) = index.nodes.get(&g.pc) else {
            continue;
        };
        let mut entry = json!({"pc":g.pc,"when":g.when,"op":i.op.name(),"operands":i.operands(),"origins":test.origins});
        if g.when
            && let Some((arg, value)) = equal(i)
        {
            if let Operand::Variable(v) = i.operands()[arg] {
                let roles = &data["dependencies"]["bindings"][v.to_string()];
                if let Some(roles) = roles.as_array() {
                    entry["roles"] = json!(roles);
                    if roles.iter().any(|r| r == "action") {
                        let syntax: Vec<_> = data["syntax"]["alternatives"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .filter(|(_, a)| a["action"] == value)
                            .map(|(id, _)| id)
                            .collect();
                        entry["syntax"] = json!(syntax);
                    }
                }
            }
            if i.operands()[arg] == Operand::Variable(SCORE) {
                entry["score"] = json!(value as i16);
            }
            if let Some(call) = source(test, arg)
                && let Some(targets) = index.targets.get(&call)
            {
                let mut counts = vec![];
                for walk in walks.iter().filter(|w| {
                    w["routine"]
                        .as_u64()
                        .is_some_and(|r| targets.contains(&(r as u32)))
                }) {
                    let reductions = walk["reductions"].as_array().into_iter().flatten();
                    for reduction in reductions.filter(|r| r["delta"] == 1) {
                        let Some((step, _, _)) = reduction["pc"]
                            .as_u64()
                            .and_then(|p| index.nodes.get(&(p as u32)))
                        else {
                            continue;
                        };
                        for guard in &step.guards {
                            let Some(&(_, attr, _)) = index.nodes.get(&guard.pc) else {
                                continue;
                            };
                            if attr.op != Op::TestAttr {
                                continue;
                            }
                            let Some(bit) = attr.operands()[1].constant() else {
                                continue;
                            };
                            let items: Vec<_> = objects
                                .iter()
                                .filter(|o| {
                                    o.attributes.iter().any(|&b| u16::from(b) == bit) == guard.when
                                })
                                .map(|o| o.id)
                                .collect();
                            let args = &index.nodes[&call].1.operands()[1..];
                            let mut candidate = json!({"call":call,"arguments":args,
                                "walk":walk,"filter_pc":guard.pc,"attribute":bit,"set":guard.when,
                                "initial_matches":items,"required_result":value});
                            let recursive = walk["reductions"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|r| {
                                    r["term"]["result"]
                                        .as_u64()
                                        .and_then(|p| index.targets.get(&(p as u32)))
                                        .is_some_and(|ids| {
                                            ids.iter().any(|&id| walk["routine"] == id)
                                        })
                                        && r["accumulator"] == reduction["accumulator"]
                                });
                            if recursive
                                && let Some(parent) = args.first().and_then(|a| a.constant())
                                && objects.iter().any(|o| o.id == parent)
                                && index.nodes.values().any(|(_, i, id)| {
                                    walk["routine"] == *id
                                        && i.op == Op::GetChild
                                        && i.operands() == [Operand::Variable(1)]
                                })
                            {
                                candidate["container"] = json!(parent);
                                candidate["placement_candidates"] =
                                    json!(placements(index, &items, parent, objects, moves));
                            }
                            counts.push(candidate);
                        }
                    }
                }
                if !counts.is_empty() {
                    entry["count_candidates"] = json!(counts);
                }
            }
        }
        result.push(entry);
    }
    result
}

pub(super) fn summarize(
    story: &Story,
    data: &Value,
    index: &Index,
    roots: &Set,
    writers: &Set,
) -> Result<Value> {
    let objects = story.objects()?;
    let walks = data["totals"]["walks"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut forms = BTreeMap::<u32, BTreeMap<u16, Vec<usize>>>::new();
    for (pos, row) in data["syntax"]["alternatives"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if row["arity"] == 2
            && let (Some(target), Some(action)) =
                (row["handler"]["address"].as_u64(), row["action"].as_u64())
        {
            forms
                .entry(target as u32)
                .or_default()
                .entry(action as u16)
                .or_default()
                .push(pos);
        }
    }
    let mut moves = BTreeMap::new();
    for (&pc, (n, i, id)) in &index.nodes {
        if !matches!(i.op, Op::InsertObj | Op::RemoveObj) {
            continue;
        }
        let roles: Vec<_> = i
            .operands()
            .iter()
            .map(|a| match a {
                Operand::Variable(v) => &data["dependencies"]["bindings"][v.to_string()],
                _ => &Value::Null,
            })
            .collect();
        let mut matches = Vec::new();
        if let [first, second] = roles.as_slice()
            && let Some(actions) = forms.get(id)
        {
            let has = |list: &Value, name: &str| {
                list.as_array().is_some_and(|a| a.iter().any(|v| v == name))
            };
            for (left, right, reversed) in [(first, second, false), (second, first, true)] {
                if has(left, "direct") && has(right, "indirect") {
                    for (action, syntax) in actions {
                        matches.push(json!({"action":action,"syntax":syntax,"reversed":reversed}));
                    }
                }
            }
        }
        moves.insert(pc,json!({"routine":id,"op":i.op.name(),"operands":i.operands(),"guards":n.guards,"roles":roles,"forms":matches}));
    }
    let predicates: BTreeMap<_, _> = roots
        .iter()
        .map(|&pc| (pc, predicates(index, pc, &objects, &moves, walks, data)))
        .collect();
    let mut writer_sites = BTreeMap::new();
    for &pc in writers {
        if let Some((node, i, id)) = index.nodes.get(&pc) {
            writer_sites.insert(
                pc,
                json!({"routine":id,"op":i.op.name(),"operands":i.operands(),
                "origins":node.origins,"guards":node.guards,"callers":index.callers.get(id)}),
            );
        }
    }
    let terms = contributions(index, &objects, story, writers);
    let positive: i64 = terms
        .iter()
        .filter_map(|t| t["delta"].as_i64())
        .filter(|d| *d > 0)
        .sum();
    let unclassified: Vec<_> = writers
        .iter()
        .filter(|&&p| !roots.contains(&p) && !terms.iter().any(|t| t["pc"] == p))
        .collect();
    Ok(
        json!({"score_sites":writer_sites,"move_writers":moves,"predicates":predicates,"contribution_candidates":terms,"positive_sum_once":positive,
        "unclassified_writers":unclassified}),
    )
}

//! Direct evidence linking milestone literals in independent candidate rules.
use super::{Gate, Model, Predicate};
use crate::{
    goal::{Compare, Expr, Leaf, Test},
    objects,
    vm::{Game, Vm},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Graph {
    version: u32,
    story_sha256: String,
    rules: Vec<Rule>,
    #[serde(default)]
    sums: Vec<ChildSum>,
}

#[derive(Deserialize)]
struct ChildSum {
    slot: u8,
    container: u16,
    property: u8,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rule {
    Literal(Candidate),
    Transfer { transfer: Transfer },
}

#[derive(Deserialize)]
struct Transfer {
    actor: u16,
    items: BTreeSet<u16>,
    destinations: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Candidate {
    effects: Vec<String>,
    requires: Vec<String>,
}

pub(super) fn complement(op: Compare) -> Compare {
    use Compare::*;
    match op {
        Eq => Ne,
        Ne => Eq,
        Lt => Ge,
        Le => Gt,
        Gt => Le,
        Ge => Lt,
    }
}

fn implies_value(op: Compare, x: i16, guard: Compare, y: i16) -> bool {
    use Compare::*;

    let (lo, hi) = match op {
        Eq => (x, x),
        Lt if x > i16::MIN => (i16::MIN, x - 1),
        Le => (i16::MIN, x),
        Gt if x < i16::MAX => (x + 1, i16::MAX),
        Ge => (x, i16::MAX),
        Ne => return guard == Ne && x == y,
        _ => return false,
    };
    match guard {
        Eq => lo == hi && lo == y,
        Ne => y < lo || y > hi,
        Lt => hi < y,
        Le => hi <= y,
        Gt => lo > y,
        Ge => lo >= y,
    }
}

#[derive(PartialEq)]
enum Atom {
    State(Leaf),
    Outside(u16, u16),
    Within(u16, u16),
    NotWithin(u16, u16),
}

impl Atom {
    fn from(leaf: Leaf, neg: bool, vm: &Vm) -> Option<Self> {
        let op = |cmp| if neg { complement(cmp) } else { cmp };
        Some(Self::State(match leaf {
            Leaf::Global(slot, cmp, n) => Leaf::Global(slot, op(cmp), n),
            Leaf::Property(id, num, cmp, n) => Leaf::Property(id, num, op(cmp), n),
            Leaf::Flag(id, bit, on) => Leaf::Flag(id, bit, on != neg),
            Leaf::Parent(id, p) if neg => return Some(Self::Outside(id, p)),
            Leaf::Parent(..) => leaf,
            Leaf::Room(ref name) => match objects::resolve(name, vm) {
                Ok(id) => Leaf::Global(0, op(Compare::Eq), id as i16),
                Err(_) if !neg => leaf,
                _ => return None,
            },
            _ => return None,
        }))
    }

    fn graph(s: &str, story: &[u8], vm: &Vm) -> Option<Self> {
        if let Some(name) = s.strip_prefix("out=") {
            return Some(Self::State(Leaf::Parent(
                objects::resolve(name, vm).ok()?,
                0,
            )));
        }
        match Predicate::parse(&Expr::Atom(s.to_string()), story, vm).ok()? {
            Predicate::Goal(Test::Leaf(leaf, _)) => Self::from(leaf, false, vm),
            Predicate::Within(a, b) => Some(Self::Within(a, b)),
            _ => None,
        }
    }

    fn implies(&self, guard: &Self) -> bool {
        use Atom::State;
        use Leaf::{Global, Parent, Property};
        match (self, guard) {
            (State(Global(a, op, x)), State(Global(b, cmp, y))) => {
                a == b && implies_value(*op, *x, *cmp, *y)
            }
            (State(Property(a, p, op, x)), State(Property(b, q, cmp, y))) => {
                a == b && p == q && implies_value(*op, *x, *cmp, *y)
            }
            (State(Parent(a, p)), Self::Within(b, q)) => a == b && p == q,
            (State(Parent(a, p)), Self::Outside(b, q)) => a == b && p != q,
            (State(Parent(a, 0)), Self::NotWithin(b, _)) => a == b,
            _ => self == guard,
        }
    }
}

#[derive(Default, serde::Serialize)]
struct Coverage<'a> {
    matched: BTreeSet<String>,
    missing: BTreeSet<String>,
    unsupported: BTreeSet<String>,
    alternatives: BTreeSet<String>,
    #[serde(skip)]
    literals: Vec<(&'a str, String, Atom)>,
}

impl<'a> Coverage<'a> {
    fn collect(
        &mut self,
        id: &'a str,
        expr: &Expr,
        neg: bool,
        optional: bool,
        story: &[u8],
        vm: &Vm,
    ) -> Result<()> {
        match expr {
            Expr::Not { not } => self.collect(id, not, !neg, optional, story, vm)?,
            Expr::All { all: items } | Expr::Any { any: items } => {
                ensure!(!items.is_empty(), "empty condition");
                let branch = matches!(expr, Expr::Any { .. }) != neg;
                for child in items {
                    self.collect(id, child, neg, optional || branch, story, vm)?;
                }
            }
            Expr::Atom(s) => {
                let label = if neg { format!("not({s})") } else { s.clone() };
                if optional {
                    self.alternatives.insert(label.clone());
                }
                let atom = match Predicate::parse(expr, story, vm)? {
                    Predicate::Goal(Test::Leaf(leaf, _)) => Atom::from(leaf, neg, vm),
                    Predicate::Within(a, p) if neg => Some(Atom::NotWithin(a, p)),
                    Predicate::Within(a, p) => Some(Atom::Within(a, p)),
                    _ => None,
                };
                if let Some(atom) = atom {
                    self.missing.insert(label.clone());
                    self.literals.push((id, label, atom));
                } else {
                    self.unsupported.insert(label);
                }
            }
        }
        Ok(())
    }
}

fn mandatory<'a>(
    gate: &'a Gate,
    closure: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> BTreeSet<&'a str> {
    match gate {
        Gate::Id(id) => std::iter::once(id.as_str())
            .chain(closure.get(id.as_str()).into_iter().flatten().copied())
            .collect(),
        Gate::All(parts) => parts
            .iter()
            .flat_map(|part| mandatory(part, closure))
            .collect(),
        Gate::Any { any } => any
            .iter()
            .map(|part| mandatory(part, closure))
            .reduce(|mut a, b| {
                a.retain(|id| b.contains(id));
                a
            })
            .unwrap_or_default(),
    }
}

pub(crate) fn compare(story: &[u8], oracle: &str, graph: &str) -> Result<Value> {
    let model: Model = serde_json::from_str(oracle)?;
    let graph: Graph = serde_json::from_str(graph)?;
    let game = Game::new(story)?;
    ensure!(graph.version == 1, "unsupported oracle or graph version");
    ensure!(
        model.story_sha256 == game.program.story().sha256()
            && graph.story_sha256 == model.story_sha256,
        "oracle or graph story mismatch"
    );
    let vm = Vm::new(&game, 1);
    let mut nodes = BTreeMap::new();
    let mut expected = BTreeSet::new();
    let mut optional = BTreeSet::new();
    let mut ancestors = BTreeMap::<&str, BTreeSet<&str>>::new();
    let order = model.order()?;
    let mut closure = BTreeMap::new();
    for &i in &order {
        let m = &model.milestones[i];
        if let Some(after) = &m.after {
            closure.insert(m.id.as_str(), mandatory(after, &closure));
        }
    }
    let required_ids = mandatory(&model.require, &closure);
    let mut strategy = BTreeSet::new();
    for i in order {
        let m = &model.milestones[i];
        let id = m.id.as_str();
        strategy.extend(
            m.strategy_after
                .iter()
                .flatten()
                .map(|parent| (parent.as_str(), id)),
        );
        let mut node = Coverage::default();
        node.collect(id, &m.reach, false, false, story, &vm)
            .with_context(|| format!("milestone {id}"))?;
        nodes.insert(id, node);
        let mut all = BTreeSet::new();
        if let Some(after) = &m.after {
            let required = mandatory(after, &BTreeMap::new());
            let mut direct = BTreeSet::new();
            after.references(&mut direct)?;
            for parent in direct {
                if required_ids.contains(id) && required.contains(parent) {
                    expected.insert((parent, id));
                } else {
                    optional.insert((parent, id));
                }
                all.insert(parent);
                all.extend(&ancestors[parent]);
            }
        }
        ancestors.insert(id, all);
    }
    let literals: Vec<_> = nodes
        .values_mut()
        .flat_map(|n| std::mem::take(&mut n.literals))
        .collect();
    let mut contributions = vec![];
    for (index, sum) in graph.sums.iter().enumerate() {
        for (from, _, source) in &literals {
            let Atom::State(Leaf::Parent(item, parent)) = source else {
                continue;
            };
            if *parent != sum.container {
                continue;
            }
            let Some(value) =
                objects::property(vm.memory(), *item, sum.property).filter(|&v| v != 0)
            else {
                continue;
            };
            for (to, _, target) in &literals {
                if from != to
                    && matches!(target,Atom::State(Leaf::Global(slot,_,_)) if *slot==sum.slot)
                {
                    contributions
                        .push(json!({"from":from,"to":to,"sum":index,"item":item,"value":value}));
                }
            }
        }
    }
    let mut unmatched = [BTreeSet::new(), BTreeSet::new()];
    let mut cache = BTreeMap::new();
    let mut candidates = BTreeSet::new();
    let mut context = BTreeSet::new();
    let mut expanded = vec![];
    let mut evidence = BTreeMap::new();
    let parents: BTreeSet<_> = literals
        .iter()
        .filter_map(|(_, _, atom)| match atom {
            Atom::State(Leaf::Parent(item, dest)) | Atom::Within(item, dest) => {
                Some((*item, *dest))
            }
            _ => None,
        })
        .collect();
    for (index, rule) in graph.rules.iter().enumerate() {
        if let Rule::Transfer { transfer } = rule {
            for &(item, dest) in &parents {
                if item != dest
                    && transfer.items.contains(&item)
                    && let Some(open) = transfer.destinations.get(&dest.to_string())
                {
                    expanded.push((
                        index,
                        Candidate {
                            requires: vec![format!("in=#{item}:#{}", transfer.actor), open.clone()],
                            effects: vec![format!("in=#{item}:#{dest}")],
                        },
                    ));
                }
            }
        }
    }
    let concrete = graph.rules.iter().enumerate().filter_map(|(i, r)| match r {
        Rule::Literal(row) => Some((i, row)),
        _ => None,
    });
    for (index, rule) in concrete.chain(expanded.iter().map(|(i, row)| (*i, row))) {
        let mut ids = [BTreeSet::new(), BTreeSet::new()];
        for (k, labels) in [&rule.requires, &rule.effects].into_iter().enumerate() {
            for s in labels {
                let hits = cache.entry((k, s)).or_insert_with(|| {
                    let mut found = BTreeSet::new();
                    if let Some(atom) = Atom::graph(s, story, &vm) {
                        for (id, label, literal) in &literals {
                            if k == 0 && literal.implies(&atom) || k == 1 && atom.implies(literal) {
                                let location = k == 0
                                    && matches!(literal, Atom::State(Leaf::Global(0, ..)))
                                    && literals
                                        .iter()
                                        .any(|(other, label2, _)| other == id && label2 != label);
                                found.insert((*id, location));
                                if k == 1 {
                                    let node = nodes.get_mut(id).unwrap();
                                    node.missing.remove(label);
                                    node.matched.insert(label.clone());
                                }
                            }
                        }
                    }
                    if found.is_empty() {
                        unmatched[k].insert(s);
                    }
                    found
                });
                ids[k].extend(hits.iter().copied());
            }
        }
        for &(from, location) in &ids[0] {
            for &(to, _) in &ids[1] {
                if from == to {
                    continue;
                }
                if location {
                    context.insert((from, to));
                } else {
                    candidates.insert((from, to));
                    evidence.entry((from, to)).or_insert(index);
                }
            }
        }
    }
    let matched: Vec<_> = expected.intersection(&candidates).collect();
    let missing: Vec<_> = expected.difference(&candidates).collect();
    let extra: Vec<_> = candidates
        .iter()
        .filter(|(a, b)| !ancestors[b].contains(a) && !strategy.contains(&(*a, *b)))
        .collect();
    let choices: Vec<_> = optional.intersection(&candidates).collect();
    let absent: Vec<_> = optional.difference(&candidates).collect();
    Ok(json!({
        "kind":"candidate-evidence","story_sha256":model.story_sha256,
        "counts":{"nodes":nodes.len(),"rules":graph.rules.len(),"matched":matched.len(),"missing":missing.len(),"extra":extra.len(),
            "alternative_matched":choices.len(),"alternative_missing":absent.len(),
            "nodes_with_effects":nodes.values().filter(|n|!n.matched.is_empty()).count()},
        "location_only":context.difference(&candidates).collect::<Vec<_>>(),
        "witnesses":evidence.iter().map(|(&(a,b),&i)|json!([a,b,i])).collect::<Vec<_>>(),
        "contributions":contributions,"nodes":nodes,"matched":matched,"missing":missing,"extra":extra,
        "required_ids":required_ids,"strategy":{"observed":strategy.intersection(&candidates).collect::<Vec<_>>(),"declared":strategy},
        "alternatives":{"matched":choices,"missing":absent},
        "unmatched":{"requires":unmatched[0],"effects":unmatched[1]}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires fixtures"]
    fn common_ancestors_survive_alternative_endings() -> Result<()> {
        let story = std::fs::read("target/world.z3")?;
        let game = Game::new(&story)?;
        let digest = game.program.story().sha256();
        let oracle = json!({"version":2,"story_sha256":digest,"win":"ended",
            "require":{"any":["left","right"]},"milestones":[
              {"id":"start","reach":"global:3=1"},
              {"id":"choice","reach":"global:4=1","after":["start"]},
              {"id":"left","reach":"global:5=1","after":["choice"]},
              {"id":"right","reach":"global:6=1","after":["choice"],"strategy_after":["left"]}]});
        let graph = json!({"version":1,"story_sha256":digest,"rules":[
            {"requires":["global:5=1"],"effects":["global:6=1"]}]});
        let row = compare(&story, &oracle.to_string(), &graph.to_string())?;
        assert_eq!(row["required_ids"], json!(["choice", "start"]));
        assert_eq!(row["missing"], json!([["start", "choice"]]));
        assert_eq!(
            row["alternatives"]["missing"],
            json!([["choice", "left"], ["choice", "right"]])
        );
        assert_eq!(row["strategy"]["observed"], json!([["left", "right"]]));
        assert_eq!(row["extra"], json!([]));
        Ok(())
    }

    #[test]
    fn signed_implication_is_directional() {
        use Compare::*;
        assert!(implies_value(Eq, -2, Ne, 0));
        assert!(!implies_value(Ne, 0, Eq, -2));
        assert!(implies_value(Lt, 0, Le, -1));
        assert!(implies_value(Ge, 1, Gt, 0));
        assert!(!implies_value(Gt, i16::MAX, Eq, i16::MAX));
        assert!(!implies_value(Le, 0, Ne, 0));
        assert!(!implies_value(Eq, 1, Lt, 1));
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn a_contribution_does_not_establish_the_total() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let game = Game::new(&story)?;
        let vm = Vm::new(&game, 1);
        let digest = game.program.story().sha256();
        let container = objects::resolve("trophy case", &vm)?;
        let item = objects::resolve("painting", &vm)?;
        let graph = json!({"version":1,"story_sha256":digest,"rules":[],
            "sums":[{"slot":1,"container":container,"property":12}]});
        let oracle = json!({"version":1,"story_sha256":digest,"win":"ended","require":["done"],
            "milestones":[{"id":"deposit","reach":"in=painting:trophy case"},
            {"id":"done","reach":"score=350","after":["deposit"]}]});
        let report = compare(&story, &oracle.to_string(), &graph.to_string())?;
        assert_eq!(
            report["contributions"],
            json!([{"from":"deposit","to":"done","item":item,"sum":0,"value":6}])
        );
        assert_eq!(report["missing"], json!([["deposit", "done"]]));
        assert_eq!(report["nodes"]["done"]["missing"], json!(["score=350"]));
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn detachment_and_reparenting_have_distinct_implications() -> Result<()> {
        let story = std::fs::read("target/world.z3")?;
        let game = Game::new(&story)?;
        let vm = Vm::new(&game, 1);
        let coin = objects::resolve("coin", &vm)?;
        let digest = game.program.story().sha256();
        let oracle = json!({"version":1,"story_sha256":digest,"win":"ended","require":["gone"],
            "milestones":[{"id":"gone","reach":{"all":[{"not":"in=coin:chest"},{"not":"within=coin:chest"}]}}]});
        let matched = |effect: &str| -> Result<Value> {
            let graph = json!({"version":1,"story_sha256":digest,"rules":[{"requires":[],"effects":[effect]}]});
            Ok(compare(&story, &oracle.to_string(), &graph.to_string())?["nodes"]["gone"]["matched"].clone())
        };
        assert_eq!(
            matched(&format!("out=#{coin}"))?,
            json!(["not(in=coin:chest)", "not(within=coin:chest)"])
        );
        assert_eq!(matched("in=coin:pouch")?, json!(["not(in=coin:chest)"]));
        assert_eq!(matched("in=coin:chest")?, json!([]));
        assert_eq!(matched("out=pouch")?, json!([]));
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn direct_candidates_and_alternative_edges() -> Result<()> {
        let story = std::fs::read("target/world.z3")?;
        let game = Game::new(&story)?;
        let vm = Vm::new(&game, 1);
        let digest = game.program.story().sha256();
        let mut oracle = json!({"version":1,"story_sha256":digest,"win":"global:6=1","require":["done"],
        "milestones":[
            {"id":"gate","reach":{"not":"clear=hatch,1"}},
            {"id":"loaded","reach":"global:9=-7","after":["gate"]},
            {"id":"hall","reach":"room=Hall"},
            {"id":"other","reach":{"any":["global:7=1","key"]}},
            {"id":"gone","reach":{"not":"in=coin:pouch"},"after":["loaded",{"any":["other","hall"]}]},
            {"id":"done","reach":{"all":["global:6=1","global:8=1"]},"after":["gone"]}
        ]});
        let flag = format!("set=#{},1", objects::resolve("hatch", &vm)?);
        let hall = format!("global:0={}", objects::resolve("Hall", &vm)?);
        let mut graph = json!({"version":1,"story_sha256":digest,"rules":[
            {"requires":[],"effects":[flag,hall],"source":"setup"},
            {"requires":[flag],"effects":["global:9=-7"]},
            {"requires":["global:9!=0",hall,flag],"effects":["out=coin"]},
            {"requires":["global:7=1","global:9!=0"],"effects":["global:6=1","global:20=1"]}
        ]});
        let run = |m: &Value, g: &Value| compare(&story, &m.to_string(), &g.to_string());
        let report = run(&oracle, &graph)?;
        assert_eq!(
            report["matched"],
            json!([["gate", "loaded"], ["loaded", "gone"]])
        );
        assert_eq!(report["missing"], json!([["gone", "done"]]));
        assert_eq!(report["alternatives"]["matched"], json!([["hall", "gone"]]));
        assert_eq!(
            report["alternatives"]["missing"],
            json!([["other", "gone"]])
        );
        assert_eq!(report["extra"], json!([]));
        assert_eq!(report["nodes"]["other"]["unsupported"], json!(["key"]));
        assert_eq!(report["nodes"]["done"]["missing"], json!(["global:8=1"]));
        assert_eq!(report["unmatched"]["effects"], json!(["global:20=1"]));
        graph["rules"][0]["requires"] = json!(["global:6=1"]);
        assert_eq!(
            run(&oracle, &graph)?["extra"],
            json!([["done", "gate"], ["done", "hall"]])
        );
        graph["version"] = json!(2);
        assert!(run(&oracle, &graph).is_err());
        graph["version"] = json!(1);
        oracle["milestones"][0]["after"] = json!(["done"]);
        assert!(run(&oracle, &graph).is_err());
        oracle["milestones"][0]["after"] = Value::Null;
        graph["story_sha256"] = json!("wrong");
        assert!(run(&oracle, &graph).is_err());
        Ok(())
    }
}

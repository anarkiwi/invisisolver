//! Demand-driven slice of the original instruction graph for V3 status-score writes.
mod goals;
use super::Result;
use dezorkify::{
    Insn, Op, Story,
    zil_ir::{Guard, Producer},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

// The second global is the score in V3 score mode (Z-machine standard 8.2.3).
const SCORE: u8 = 17;
type Set = BTreeSet<u32>;
#[derive(Deserialize)]
struct Ir {
    routines: Vec<Body>,
    dependencies: Dependencies,
}
#[derive(Deserialize)]
struct Body {
    id: u32,
    instructions: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    pc: u32,
    #[serde(default)]
    guards: Vec<Guard>,
    origins: Vec<Vec<Producer>>,
    #[serde(default)]
    return_origins: Vec<Producer>,
    #[serde(default)]
    origin_paths: Vec<Incoming>,
    call: Option<Call>,
}
#[derive(Deserialize)]
struct Incoming {
    guards: Vec<Guard>,
}
#[derive(Deserialize)]
struct Call {
    targets: Option<Vec<u32>>,
}
#[derive(Deserialize)]
struct Dependencies {
    regions: Vec<Region>,
    routines: Vec<Footprint>,
}
#[derive(Deserialize)]
struct Footprint {
    accesses: Vec<Access>,
}
#[derive(Deserialize)]
struct Access {
    pc: u32,
    #[serde(default)]
    reads: Vec<usize>,
}
#[derive(Deserialize)]
struct Region {
    kind: String,
    variable: Option<u8>,
    object: Option<u16>,
    property: Option<u16>,
    bit: Option<u16>,
    link: Option<String>,
    address: Option<u16>,
    #[serde(default)]
    overlaps: Vec<usize>,
    writers: Vec<Write>,
    closed: bool,
}
#[derive(Deserialize)]
struct Write {
    pc: u32,
    literal: Option<u16>,
}
impl Region {
    fn aliases(&self, other: &Self) -> bool {
        let compatible = |x: Option<u16>, y: Option<u16>| x.is_none() || y.is_none() || x == y;
        self.kind == other.kind
            && compatible(self.object, other.object)
            && match self.kind.as_str() {
                "property" => compatible(self.property, other.property),
                "attribute" => compatible(self.bit, other.bit),
                "link" => self.link == other.link,
                "table" => self.address.is_none() || other.address.is_none(),
                _ => false,
            }
    }
}
struct Index<'a> {
    nodes: BTreeMap<u32, (&'a Node, Insn, u32)>,
    targets: BTreeMap<u32, Set>,
    callers: BTreeMap<u32, Set>,
    returns: BTreeMap<u32, Set>,
    reads: BTreeMap<u32, &'a [usize]>,
    writers: Vec<Set>,
}
impl<'a> Index<'a> {
    fn new(story: &Story, ir: &'a Ir, observed: &BTreeSet<(u32, u32)>) -> Result<Self> {
        let mut nodes = BTreeMap::new();
        let mut targets = BTreeMap::<_, Set>::new();
        let mut returns = BTreeMap::<_, Set>::new();
        for body in &ir.routines {
            returns.entry(body.id).or_default();
            for n in &body.instructions {
                let i = story.decode(n.pc)?;
                if nodes.insert(n.pc, (n, i, body.id)).is_some() {
                    return Err(format!("duplicate instruction {}", n.pc).into());
                }
                if let Some(call) = &n.call {
                    targets
                        .entry(n.pc)
                        .or_default()
                        .extend(call.targets.iter().flatten());
                }
                if !n.return_origins.is_empty()
                    || matches!(
                        i.op,
                        Op::Ret | Op::RetPopped | Op::Rtrue | Op::Rfalse | Op::PrintRet
                    )
                    || i.branch
                        .is_some_and(|b| matches!(b.to, dezorkify::Target::Return(_)))
                {
                    returns.entry(body.id).or_default().insert(n.pc);
                }
            }
        }
        for &(pc, target) in observed {
            if let Some(set) = targets.get_mut(&pc) {
                set.insert(target);
            }
        }
        let mut callers = BTreeMap::<_, Set>::new();
        for (&pc, set) in &targets {
            for &id in set {
                callers.entry(id).or_default().insert(pc);
            }
        }
        let deps = &ir.dependencies;
        let reads = deps
            .routines
            .iter()
            .flat_map(|f| &f.accesses)
            .map(|a| (a.pc, a.reads.as_slice()))
            .collect();
        let mut writers = vec![];
        for r in &deps.regions {
            let mut sites = Set::new();
            for &id in &r.overlaps {
                sites.extend(
                    deps.regions
                        .get(id)
                        .ok_or("invalid region overlap")?
                        .writers
                        .iter()
                        .map(|w| w.pc),
                );
            }
            sites.extend(r.writers.iter().map(|w| w.pc));
            for other in deps
                .regions
                .iter()
                .filter(|s| !s.writers.is_empty() && r.aliases(s))
            {
                sites.extend(other.writers.iter().map(|w| w.pc));
            }
            writers.push(sites);
        }
        Ok(Self {
            nodes,
            targets,
            returns,
            callers,
            reads,
            writers,
        })
    }
}

pub(super) fn analyze(
    story: &Story,
    data: &Value,
    observed: &BTreeSet<(u32, u32)>,
    goal: i16,
) -> Result<Value> {
    if story.layout().version != 3 || story.bytes()[1] & 2 != 0 {
        return Err("expected a V3 score story".into());
    }
    if data["story"]["sha256"] != story.sha256() {
        return Err("IR hash mismatch".into());
    }
    let ir = Ir::deserialize(data)?;
    let index = Index::new(story, &ir, observed)?;
    let regions = &ir.dependencies.regions;
    let score = regions
        .iter()
        .find(|r| r.kind == "global" && r.variable == Some(SCORE))
        .ok_or("no score region in IR")?;
    let score_writers: Set = score.writers.iter().map(|w| w.pc).collect();
    let roots: Set = score
        .writers
        .iter()
        .filter(|w| w.literal == Some(goal as u16))
        .map(|w| w.pc)
        .collect();
    let mut queue: VecDeque<_> = if roots.is_empty() {
        &score_writers
    } else {
        &roots
    }
    .iter()
    .copied()
    .collect();
    let mut dependencies = BTreeMap::<u32, Set>::new();
    let mut guards = BTreeMap::new();
    let mut open_calls = Set::new();
    let mut unknown_operands = Set::new();
    let mut missing = Set::new();
    let mut used = BTreeSet::new();
    let mut reads = BTreeMap::new();
    let mut calls = BTreeMap::new();
    let mut seen: Set = queue.iter().copied().collect();
    let bar = indicatif::ProgressBar::new(index.nodes.len() as u64);
    while let Some(pc) = queue.pop_front() {
        let Some(&(n, _, routine)) = index.nodes.get(&pc) else {
            missing.insert(pc);
            continue;
        };
        bar.inc(1);
        let mut next: Set = n.guards.iter().map(|g| g.pc).collect();
        guards.insert(pc, &n.guards);
        next.extend(
            n.origin_paths
                .iter()
                .flat_map(|p| p.guards.iter().map(|g| g.pc)),
        );
        if n.origins.iter().any(Vec::is_empty) {
            unknown_operands.insert(pc);
        }
        for p in n.origins.iter().flatten().chain(&n.return_origins) {
            if let Producer::Result(producer) = p {
                next.insert(*producer);
            }
        }
        // Entering this routine and obtaining its arguments both depend on the caller.
        next.extend(index.callers.get(&routine).into_iter().flatten());
        if let Some(call) = &n.call {
            if call.targets.is_none() {
                open_calls.insert(pc);
            }
            calls.insert(pc, &index.targets[&pc]);
            for target in &index.targets[&pc] {
                if let Some(sites) = index.returns.get(target) {
                    next.extend(sites);
                } else {
                    open_calls.insert(pc);
                }
            }
        }
        let regions_read = index.reads.get(&pc).copied().unwrap_or_default();
        if !regions_read.is_empty() {
            reads.insert(pc, regions_read);
        }
        for &id in regions_read {
            let writers = index.writers.get(id).ok_or("invalid read region")?;
            // Shared wildcard regions can have a writer at every output instruction.
            if used.insert(id) {
                queue.extend(writers.iter().copied().filter(|p| seen.insert(*p)));
            }
            if regions[id].kind == "global" {
                next.extend(writers);
            }
        }
        queue.extend(next.iter().copied().filter(|p| seen.insert(*p)));
        dependencies.insert(pc, next);
    }
    bar.abandon();
    let region_writers: BTreeMap<_, _> = used.iter().map(|&id| (id, &index.writers[id])).collect();
    let open_regions: Vec<_> = used.iter().filter(|&&id| !regions[id].closed).collect();
    let obligations = goals::summarize(story, data, &index, &roots, &score_writers)?;
    Ok(
        json!({"sha256":story.sha256(),"goal":goal,"roots":roots,"score_writers":score_writers,
        "guards":guards,"dependencies":dependencies,"calls":calls,"open_calls":open_calls,
        "reads":reads,"region_writers":region_writers,"open_regions":open_regions,"missing_pcs":missing,"unknown_operands":unknown_operands,
        "obligations":obligations}),
    )
}

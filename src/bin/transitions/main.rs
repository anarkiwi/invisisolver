//! Compile guarded V3 effects independently of validation inputs.
mod audit;
mod edges;
mod eval;
mod input;
#[cfg(test)]
mod tests;

use clap::Parser;
use dezorkify::Story;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Set = BTreeSet<u32>;

#[derive(Parser)]
struct Args {
    story: PathBuf,
    ir: PathBuf,
    /// Validate line commands in independent fresh machines instead of printing the graph.
    #[arg(long)]
    replay: Vec<PathBuf>,
    #[arg(long, default_value_t = 1)]
    seed: u32,
}

fn number(v: &Value) -> Result<u32> {
    Ok(v.as_u64().ok_or("expected unsigned IR field")?.try_into()?)
}

fn array(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

#[derive(Default)]
struct Summary {
    writes: Set,
    predicates: Set,
    open: Set,
    calls: BTreeSet<usize>,
}

fn closure(start: usize, contexts: &[Summary]) -> Result<Value> {
    let mut pending = vec![start];
    let mut seen = BTreeSet::new();
    let mut writes = Set::new();
    let mut predicates = Set::new();
    let mut open = Set::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let c = contexts.get(id).ok_or("unknown handler context")?;
        pending.extend(&c.calls);
        writes.extend(&c.writes);
        predicates.extend(&c.predicates);
        open.extend(&c.open);
    }
    Ok(json!({"contexts":seen,"writes":writes,"predicates":predicates,"open":open}))
}

fn extract(ir: &Value) -> Result<Value> {
    let paths = &ir["effect_paths"];
    let deps = &ir["dependencies"];
    let mut nodes = BTreeMap::new();
    let mut expressions = BTreeMap::new();
    for body in array(&ir["routines"]) {
        for i in array(&body["instructions"]) {
            nodes.insert(number(&i["pc"])?, i);
        }
        for expr in array(&body["guard_expressions"]) {
            expressions.insert(number(&expr["pc"])?, expr);
        }
    }
    let mut writes = BTreeMap::new();
    let mut producers: BTreeMap<u32, Set> = BTreeMap::new();
    for routine in array(&deps["routines"]) {
        for access in array(&routine["accesses"]) {
            let pc = number(&access["pc"])?;
            if let Some(ids) = access["writes"].as_array() {
                writes.insert(pc, ids);
                for id in ids {
                    producers.entry(number(id)?).or_default().insert(pc);
                }
            }
        }
    }
    let mut edges = edges::infer(ir, &nodes)?;
    let routines: Vec<_> = array(&paths["contexts"])
        .map(|c| number(&c["routine"]))
        .collect::<Result<_>>()?;
    let mut contexts = Vec::new();
    for context in array(&paths["contexts"]) {
        let mut summary = Summary::default();
        for s in array(&context["sites"]) {
            let pc = number(&s["pc"])?;
            for callee in array(&s["callees"])
                .chain(array(&s["property_call"]["candidates"]).map(|c| &c["context"]))
            {
                let id = number(callee)? as usize;
                summary.calls.insert(id);
                edges
                    .entry(pc)
                    .or_default()
                    .insert(*routines.get(id).ok_or("unknown call context")?);
            }
            if s["unresolved"] == true || s["redispatch"] == true {
                summary.open.insert(pc);
            }
            if writes.contains_key(&pc) {
                summary.writes.insert(pc);
            }
            for guard in array(&s["guards"]) {
                summary.predicates.insert(number(&guard["pc"])?);
            }
        }
        contexts.push(summary);
    }
    let mut summaries = BTreeMap::new();
    for queue in array(&paths["queues"]) {
        for invoke in array(&queue["invocations"]) {
            for reg in array(&queue["registrations"]) {
                if let Some(packed) = reg["packed"].as_u64() {
                    edges
                        .entry(number(&invoke["pc"])?)
                        .or_default()
                        .insert(2 * packed as u32);
                }
            }
        }
    }
    for root in array(&paths["roots"])
        .chain(array(&paths["callbacks"]))
        .chain(
            array(&paths["queues"])
                .flat_map(|q| array(&q["registrations"]))
                .filter(|r| r["context"].is_number()),
        )
    {
        let id = number(&root["context"])? as usize;
        if let Some(stage) = root["stage"].as_u64() {
            edges
                .entry(stage as u32)
                .or_default()
                .insert(*routines.get(id).ok_or("unknown root")?);
        }
        if let std::collections::btree_map::Entry::Vacant(e) = summaries.entry(id) {
            e.insert(closure(id, &contexts)?);
        }
    }
    Ok(
        json!({"story":ir["story"],"roots":paths["roots"],"callbacks":paths["callbacks"],"queues":paths["queues"],
        "contexts":paths["contexts"],"summaries":summaries,"expressions":expressions,"writers":producers,
        "edges":edges,"regions":deps["regions"],"writes":writes,"bindings":deps["bindings"],"prompts":deps["prompts"],"syntax":ir["syntax"]["alternatives"],"nodes":nodes}),
    )
}

fn main() -> Result<()> {
    let args = Args::parse();
    let story = Story::new(fs::read(args.story)?)?;
    let ir: Value = serde_json::from_slice(&fs::read(args.ir)?)?;
    if story.layout().version != 3 || ir["story"]["sha256"] != story.sha256() {
        return Err("expected matching V3 story and IR".into());
    }
    let graph = extract(&ir)?;
    drop(ir);
    let output = if args.replay.is_empty() {
        graph
    } else {
        audit::run(story, &graph, args.seed, &args.replay)?
    };
    serde_json::to_writer(io::stdout().lock(), &output)?;
    Ok(())
}

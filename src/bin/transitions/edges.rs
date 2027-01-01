//! Recover candidate indirect targets from the provenance of the called value.
use super::{Result, Set, array, number};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn infer(ir: &Value, nodes: &BTreeMap<u32, &Value>) -> Result<BTreeMap<u32, Set>> {
    let mut fields: BTreeMap<u32, Set> = BTreeMap::new();
    for obj in array(&ir["objects"]) {
        for field in array(&obj["fields"]) {
            if !field["candidate_routine"].is_null() {
                fields
                    .entry(number(&field["property"])?)
                    .or_default()
                    .insert(number(&field["candidate_routine"])?);
            }
        }
    }
    let mut edges: BTreeMap<u32, Set> = BTreeMap::new();
    for (&pc, i) in nodes {
        if i["call"].is_null() || !i["call"]["targets"].is_null() {
            continue;
        }
        for origin in array(&i["origins"][0]) {
            let Some(read) = origin["result"]
                .as_u64()
                .and_then(|r| nodes.get(&(r as u32)))
            else {
                continue;
            };
            if read["op"] == "get_prop" {
                for prop in array(&read["origins"][1]) {
                    if let Some(targets) = prop["constant"]
                        .as_u64()
                        .and_then(|id| fields.get(&(id as u32)))
                    {
                        edges.entry(pc).or_default().extend(targets);
                    }
                }
            }
        }
    }
    let exits = &ir["exits"];
    for reader in array(&exits["readers"]) {
        for rule in array(&reader["rules"]) {
            for deed in array(&rule["deeds"]) {
                let by = &deed["datum"]["returned"]["by"];
                if by.is_null() {
                    continue;
                }
                for exit in array(&exits["exits"]) {
                    if exit["reader"] == reader["at"]
                        && exit["size"] == rule["size"]
                        && !exit["routine"].is_null()
                    {
                        edges
                            .entry(number(by)?)
                            .or_default()
                            .insert(number(&exit["routine"])?);
                    }
                }
            }
        }
    }
    Ok(edges)
}

//! Strong bisimulation of the explored, command-labelled prompt graph.
use crate::policy::Edge;
use std::collections::{HashMap, HashSet};

const ROOT: usize = 3;

/// Returns a dense class map and one command per distinct effect in each class.
pub fn reduce(nodes: usize, edges: &[Edge]) -> (Vec<usize>, Vec<Edge>) {
    let mut labels = HashMap::new();
    let mut outgoing = vec![Vec::new(); nodes];
    let mut incoming = vec![Vec::new(); nodes];
    for edge in edges {
        let next = labels.len();
        let label = *labels.entry(edge.command.as_str()).or_insert(next);
        outgoing[edge.source].push((label, edge));
        for &to in &edge.outcomes {
            incoming[to].push(edge.source);
        }
    }

    let mut class: Vec<_> = (0..nodes).map(|v| v.min(ROOT)).collect();
    let mut sizes = vec![1, 1, 1, nodes - ROOT];
    let mut dirty: Vec<_> = (ROOT..nodes).collect();
    let mut queued = vec![false; nodes];
    while !dirty.is_empty() {
        let mut groups = HashMap::new();
        for v in dirty.drain(..) {
            queued[v] = false;
            let old = class[v];
            sizes[old] -= 1;
            let mut signature = Vec::with_capacity(outgoing[v].len());
            for &(label, edge) in &outgoing[v] {
                if edge.outcomes.is_empty() {
                    signature.push((label, usize::MAX));
                }
                signature.extend(edge.outcomes.iter().map(|&to| (label, class[to])));
            }
            signature.sort_unstable();
            signature.dedup();
            groups
                .entry((old, signature))
                .or_insert_with(Vec::new)
                .push(v);
        }
        // A dirty predecessor gains a fresh target class, so cannot match a clean peer.
        let mut splits: Vec<_> = groups.into_iter().map(|((old, _), vs)| (old, vs)).collect();
        splits.sort_unstable_by_key(|(_, vs)| std::cmp::Reverse(vs.len()));
        for (old, vs) in splits {
            if sizes[old] == 0 {
                sizes[old] = vs.len();
                continue;
            }
            let fresh = sizes.len();
            sizes.push(vs.len());
            for v in vs {
                class[v] = fresh;
                for &pred in &incoming[v] {
                    if pred >= ROOT && !queued[pred] {
                        queued[pred] = true;
                        dirty.push(pred);
                    }
                }
            }
        }
    }

    let mut ids = vec![usize::MAX; sizes.len()];
    let mut representatives = Vec::new();
    for (v, c) in class.iter_mut().enumerate() {
        if ids[*c] == usize::MAX {
            ids[*c] = representatives.len();
            representatives.push(v);
        }
        *c = ids[*c];
    }
    let mut reduced = Vec::new();
    for (source, v) in representatives.into_iter().enumerate().skip(ROOT) {
        let mut actions = Vec::new();
        let mut index = HashMap::new();
        for &(label, edge) in &outgoing[v] {
            let id = *index.entry(label).or_insert_with(|| {
                actions.push((edge, Vec::new()));
                actions.len() - 1
            });
            actions[id]
                .1
                .extend(edge.outcomes.iter().map(|&to| class[to]));
        }
        let mut seen = HashSet::new();
        for (edge, mut outcomes) in actions {
            outcomes.sort_unstable();
            outcomes.dedup();
            if seen.insert(outcomes.clone()) {
                reduced.push(Edge {
                    source,
                    command: edge.command.clone(),
                    outcomes,
                });
            }
        }
    }
    (class, reduced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(source: usize, command: &str, outcomes: &[usize]) -> Edge {
        Edge {
            source,
            command: command.into(),
            outcomes: outcomes.to_vec(),
        }
    }

    #[test]
    fn cycles_aliases_and_multiple_draws() {
        let edges = [
            edge(3, "take", &[4, 5]),
            edge(3, "get", &[5]),
            edge(4, "try", &[0, 5]),
            edge(5, "try", &[4, 0, 4]),
            edge(6, "try", &[0]),
            edge(6, "try", &[6]),
            edge(7, "retry", &[7, 0]),
        ];
        let (map, reduced) = reduce(8, &edges);
        assert_eq!(map, [0, 1, 2, 3, 4, 4, 4, 5]);
        assert_eq!(reduced.len(), 3);
        assert_eq!(reduced[0].command, "take");
        assert_eq!(reduced[0].outcomes, [4]);
        assert_eq!(reduced[1].outcomes, [0, 4]);
    }

    #[test]
    fn propagates_terminal_distinctions_to_ancestors() {
        let edges = [
            edge(3, "go", &[5]),
            edge(4, "go", &[6]),
            edge(5, "go", &[7]),
            edge(6, "go", &[8]),
            edge(7, "go", &[0]),
            edge(8, "go", &[1]),
            edge(9, "go", &[2]),
            edge(10, "go", &[]),
        ];
        let (map, reduced) = reduce(12, &edges);
        assert_eq!(map, (0..12).collect::<Vec<_>>());
        assert_eq!(reduced.len(), edges.len());
    }
}

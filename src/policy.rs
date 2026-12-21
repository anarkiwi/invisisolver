use std::collections::VecDeque;

pub struct Edge {
    pub source: usize,
    pub command: String,
    pub outcomes: Vec<usize>,
}

/// Minimum guaranteed turns and first edge, breaking ties by input order.
/// Node zero is success, one is failure. Unknown leaves cannot certify a win.
pub fn solve(nodes: usize, edges: &[Edge]) -> Vec<Option<(usize, usize)>> {
    let mut incoming = vec![Vec::new(); nodes];
    let mut pending = Vec::with_capacity(edges.len());
    for (id, edge) in edges.iter().enumerate() {
        pending.push(edge.outcomes.len());
        for &to in &edge.outcomes {
            incoming[to].push(id);
        }
    }

    let mut policy = vec![None; nodes];
    policy[0] = Some((0, usize::MAX));
    let mut queue = VecDeque::from([0usize]);
    while let Some(to) = queue.pop_front() {
        // FIFO visits unit-cost layers in order. The last outcome sets the worst cost.
        let cost = policy[to].unwrap().0 + 1;
        for &id in &incoming[to] {
            pending[id] -= 1;
            let from = edges[id].source;
            if pending[id] != 0 || from < 2 {
                continue;
            }
            let candidate = (cost, id);
            match policy[from] {
                None => {
                    policy[from] = Some(candidate);
                    queue.push_back(from);
                }
                Some(old) => policy[from] = Some(old.min(candidate)),
            }
        }
    }
    policy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(source: usize, outcomes: &[usize]) -> Edge {
        Edge {
            source,
            command: format!("go {source}"),
            outcomes: outcomes.to_vec(),
        }
    }

    #[test]
    fn rejects_loss_unknown_and_unbounded_retry() {
        let edges = [
            edge(2, &[0, 1]),
            edge(3, &[0, 4]),
            edge(4, &[3]),
            edge(5, &[0, 6]),
            edge(7, &[]),
            edge(1, &[0]),
        ];
        assert_eq!(solve(8, &edges)[1..], [None; 7]);
    }

    #[test]
    fn minimizes_worst_case_and_breaks_ties_after_propagation() {
        let edges = [
            edge(2, &[0, 5]),
            edge(2, &[4, 3]),
            edge(2, &[3]),
            edge(3, &[0]),
            edge(4, &[0, 0]),
            edge(5, &[4]),
            edge(4, &[2]),
            edge(6, &[2, 3, 5]),
        ];
        let policy = solve(7, &edges);
        assert_eq!(policy[2], Some((2, 1)));
        assert_eq!(policy[4], Some((1, 4)));
        assert_eq!(policy[6], Some((3, 7)));
        assert_eq!(edges[policy[6].unwrap().1].command, "go 6");
    }
}

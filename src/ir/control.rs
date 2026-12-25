//! Branch outcomes selecting each block, with retreating edges treated as exits.
use super::ssa::{Edge, Function};
use std::collections::{BTreeMap, BTreeSet};

/// Any listed outcome suffices, together with the conditions of its own block.
pub(super) type Control = BTreeMap<usize, BTreeSet<(usize, bool)>>;

/// Outgoing edges of a block. The condition is absent for unconditional flow.
pub(super) fn edges(f: &Function, block: usize) -> impl Iterator<Item = (Option<bool>, &Edge)> {
    let test = f.blocks[&block].last().and_then(|pc| f.tests.get(pc));
    std::iter::once((test.map(|t| !t.nonzero), &f.exits[&block]))
        .chain(test.map(|t| (Some(t.nonzero), &t.taken)))
}

fn order(f: &Function) -> Vec<usize> {
    let mut done = Vec::new();
    let mut stack = vec![(f.entry, false)];
    let mut entered = BTreeSet::new();
    while let Some((block, leave)) = stack.pop() {
        if leave {
            done.push(block);
            continue;
        }
        if !entered.insert(block) {
            continue;
        }
        stack.push((block, true));
        for (_, edge) in edges(f, block) {
            if let Edge::Pc(to) = edge
                && !entered.contains(to)
            {
                stack.push((*to, false));
            }
        }
    }
    done.reverse();
    done
}

/// Whether the latest branch outcomes select a block.
pub(super) fn admits(f: &Function, block: usize, outcomes: &BTreeMap<usize, bool>) -> bool {
    let mut pending = vec![block];
    let mut seen = BTreeSet::new();
    while let Some(block) = pending.pop() {
        let Some(parents) = f.control.get(&block) else {
            return true;
        };
        for (pc, nonzero) in parents {
            if outcomes.get(pc) == Some(nonzero) && seen.insert(*pc) {
                pending.push(f.block(*pc));
            }
        }
    }
    false
}

/// Control dependences of the acyclic flow graph and the edges removed from it.
pub(super) fn analyze(f: &Function) -> (Control, BTreeSet<(usize, usize)>) {
    let order = order(f);
    let rank: BTreeMap<_, _> = order.iter().enumerate().map(|(i, &b)| (b, i)).collect();
    let mut retreats = BTreeSet::new();
    // The virtual exit is None at depth zero.
    let mut joins = BTreeMap::<usize, (Option<usize>, usize)>::new();
    let mut control = Control::new();
    for &block in order.iter().rev() {
        let next = edges(f, block)
            .map(|(condition, edge)| {
                let to = match edge {
                    Edge::Pc(to) if rank[to] > rank[&block] => Some(*to),
                    Edge::Pc(to) => {
                        retreats.insert((*f.blocks[&block].last().unwrap(), *to));
                        None
                    }
                    _ => None,
                };
                (condition, to)
            })
            .collect::<Vec<_>>();
        let depth = |b: Option<usize>| b.map_or(0, |b| joins[&b].1);
        let up = |b: Option<usize>| b.and_then(|b| joins[&b].0);
        let join = next
            .iter()
            .map(|e| e.1)
            .reduce(|mut a, mut b| {
                while a != b {
                    if depth(a) >= depth(b) {
                        a = up(a);
                    } else {
                        b = up(b);
                    }
                }
                a
            })
            .unwrap();
        let level = depth(join) + 1;
        let pc = *f.blocks[&block].last().unwrap();
        for (condition, mut at) in next {
            while at != join {
                let to = at.unwrap();
                control
                    .entry(to)
                    .or_default()
                    .insert((pc, condition.unwrap()));
                at = joins[&to].0;
            }
        }
        joins.insert(block, (join, level));
    }
    (control, retreats)
}

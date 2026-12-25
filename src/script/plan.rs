//! Tasks that a script declares with what each has to wait for, and the orders they can run in.
use anyhow::{Context, Result, ensure};
use rhai::FnPtr;

/// Starts the error for constraints that no order meets.
pub(super) const CYCLE: &str = "tasks wait for each other";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    pub task: String,
    pub after: String,
}

/// Which of the allowed orders to play.
#[derive(Clone, Debug)]
pub(super) enum Order {
    /// As declared, moving a task back only as far as its constraints require.
    Declared,
    /// Any allowed order, picked by the seed.
    Shuffled,
    /// The same with one constraint turned round. The task then waits for what the other waited for.
    Reversed(Edge),
    /// Any allowed order, without one upkeep.
    Neglected(String),
}

pub(super) struct Task {
    pub name: String,
    pub after: Vec<String>,
    pub body: FnPtr,
}

/// A need that has to be met between tasks before it becomes due.
#[derive(Clone)]
pub(super) struct Upkeep {
    pub name: String,
    pub due: FnPtr,
    pub step: FnPtr,
}

/// A step of the SplitMix64 generator.
fn draw(state: &mut u64) -> usize {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) as usize
}

/// Put tasks, given by name and constraints, in an order that meets the constraints.
pub(super) fn schedule(
    tasks: &[(&str, &[String])],
    order: &Order,
    seed: u32,
) -> Result<Vec<usize>> {
    let find = |name: &str| {
        let mut found = (0..tasks.len()).filter(|&i| tasks[i].0 == name);
        let id = found
            .next()
            .with_context(|| format!("no task {name:?} to wait for"))?;
        ensure!(found.next().is_none(), "two tasks are named {name:?}");
        Ok(id)
    };
    let mut edges = Vec::new();
    for (i, (name, after)) in tasks.iter().enumerate() {
        ensure!(find(name)? == i, "two tasks are named {name:?}");
        for other in *after {
            let turned =
                matches!(order, Order::Reversed(e) if e.task == *name && e.after == *other);
            let other = find(other)?;
            if turned {
                edges.push((i, other));
                for before in tasks[other].1 {
                    edges.push((find(before)?, i));
                }
            } else {
                edges.push((other, i));
            }
        }
    }
    let mut state = seed.into();
    let mut left: Vec<_> = (0..tasks.len()).collect();
    let mut found = Vec::new();
    while !left.is_empty() {
        let waits = |&i: &usize| edges.iter().any(|e| e.1 == i && left.contains(&e.0));
        let ready: Vec<_> = (0..left.len()).filter(|&at| !waits(&left[at])).collect();
        ensure!(
            !ready.is_empty(),
            "{CYCLE}: {}",
            left.iter()
                .map(|&i| tasks[i].0)
                .collect::<Vec<_>>()
                .join(", ")
        );
        let pick = match order {
            Order::Declared => 0,
            Order::Shuffled | Order::Reversed(_) | Order::Neglected(_) => {
                draw(&mut state) % ready.len()
            }
        };
        found.push(left.remove(ready[pick]));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    type Plan<'a> = &'a [(&'a str, &'a [&'a str])];

    fn orders(order: &Order, tasks: Plan) -> Result<BTreeSet<Vec<usize>>> {
        let owned: Vec<Vec<String>> = tasks
            .iter()
            .map(|(_, after)| after.iter().map(|&s| s.into()).collect())
            .collect();
        let tasks: Vec<_> = tasks
            .iter()
            .zip(&owned)
            .map(|(t, a)| (t.0, &a[..]))
            .collect();
        (0..64).map(|seed| schedule(&tasks, order, seed)).collect()
    }

    #[test]
    fn orders_meet_the_constraints() -> Result<()> {
        let tasks: Plan = &[("c", &["a"]), ("a", &[]), ("b", &[])];
        assert_eq!(
            orders(&Order::Declared, tasks)?,
            BTreeSet::from([vec![1, 0, 2]])
        );
        let all = BTreeSet::from([vec![1, 0, 2], vec![1, 2, 0], vec![2, 1, 0]]);
        assert_eq!(orders(&Order::Shuffled, tasks)?, all);
        let turned = Order::Reversed(Edge {
            task: "c".into(),
            after: "a".into(),
        });
        let all = BTreeSet::from([vec![0, 1, 2], vec![0, 2, 1], vec![2, 0, 1]]);
        assert_eq!(orders(&turned, tasks)?, all);
        let chain: Plan = &[("b", &[]), ("a", &["b"]), ("c", &["a"])];
        assert_eq!(orders(&turned, chain)?, BTreeSet::from([vec![0, 2, 1]]));
        Ok(())
    }

    #[test]
    fn impossible_plans_are_errors() {
        let cases: [(Plan, &str); 3] = [
            (&[("a", &["b"])], "no task \"b\""),
            (&[("a", &["b"]), ("b", &["a"])], "wait for each other: a, b"),
            (&[("a", &[]), ("a", &[])], "two tasks"),
        ];
        for (tasks, reason) in cases {
            let error = orders(&Order::Declared, tasks).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }
}

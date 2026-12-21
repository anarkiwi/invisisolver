//! Unit-cost planning over finite-domain guarded assignments.
use anyhow::{Result, bail, ensure};
use std::{collections::HashSet, rc::Rc, time::Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub command: String,
    pub guard: Vec<(usize, u16)>,
    pub set: Vec<(usize, u16)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub initial: Vec<u16>,
    pub rules: Vec<Rule>,
    pub goal: (usize, u16),
    pub timer: Option<usize>,
}

impl Model {
    pub fn step(&self, s: &[u16], rule: usize) -> Option<Vec<u16>> {
        let r = self.rules.get(rule)?;
        if s.len() != self.initial.len() || !r.guard.iter().all(|&(i, x)| s.get(i) == Some(&x)) {
            return None;
        }
        let mut next = s.to_vec();
        if let Some(i) = self.timer {
            let t = next.get_mut(i)?;
            *t = t.saturating_sub(1);
        }
        for &(i, x) in &r.set {
            *next.get_mut(i)? = x;
        }
        Some(next)
    }

    pub fn solve(&self, limit: usize) -> Result<Vec<usize>> {
        let (slot, value) = self.goal;
        let n = self.initial.len();
        ensure!(limit > 0, "state limit must be positive");
        ensure!(
            slot < n && self.timer.is_none_or(|i| i < n),
            "invalid goal or timer index"
        );
        for r in &self.rules {
            ensure!(
                r.guard.iter().chain(&r.set).all(|&(i, _)| i < n),
                "invalid variable in {}",
                r.command
            );
        }
        let start = Instant::now();
        let root = Rc::<[u16]>::from(self.initial.as_slice());
        let mut seen = HashSet::from([root.clone()]);
        let mut nodes = vec![(root, None::<(usize, usize)>)];
        let mut head = 0;
        let mut depth = 0;
        while head < nodes.len() {
            let end = nodes.len();
            eprintln!(
                "model depth={depth} states={end}/{limit} frontier={} {:.0} states/s",
                end - head,
                end as f64 / start.elapsed().as_secs_f64()
            );
            for parent in head..end {
                if nodes[parent].0[slot] == value {
                    let mut path = Vec::with_capacity(depth);
                    let mut cursor = parent;
                    while let Some((prev, rule)) = nodes[cursor].1 {
                        path.push(rule);
                        cursor = prev;
                    }
                    path.reverse();
                    return Ok(path);
                }
            }
            for parent in head..end {
                for id in 0..self.rules.len() {
                    let Some(next) = self.step(&nodes[parent].0, id) else {
                        continue;
                    };
                    let state = Rc::<[u16]>::from(next);
                    if seen.insert(state.clone()) {
                        ensure!(nodes.len() < limit, "model state budget exceeded");
                        nodes.push((state, Some((parent, id))));
                    }
                }
            }
            head = end;
            depth += 1;
        }
        bail!("unreachable model goal")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn timed() -> Model {
        let rule = |name: &str, guard, set| Rule {
            command: name.into(),
            guard,
            set,
        };
        Model {
            initial: vec![0, 0],
            goal: (0, 2),
            timer: Some(1),
            rules: vec![
                rule("wait", vec![], vec![]),
                rule("start", vec![(0, 0)], vec![(0, 1), (1, 2)]),
                rule("finish", vec![(0, 1), (1, 1)], vec![(0, 2)]),
            ],
        }
    }
    #[test]
    fn timer_and_shortcut() -> Result<()> {
        let mut m = timed();
        assert_eq!(m.step(&m.initial, 2), None);
        assert_eq!(m.step(&[0, 1], 1), Some(vec![1, 2]));
        assert_eq!(m.step(&[1, 1], 2), Some(vec![2, 0]));
        assert_eq!(m.solve(5)?, vec![1, 0, 2]);
        m.rules[2].guard.clear();
        assert_eq!(m.solve(3)?, vec![2]);
        Ok(())
    }
    #[test]
    fn cycles_bounds_and_empty_plan() -> Result<()> {
        let mut m = timed();
        assert!(m.solve(1).unwrap_err().to_string().contains("budget"));
        m.timer = None;
        assert!(m.solve(2).unwrap_err().to_string().contains("unreachable"));
        m.goal = (0, 0);
        assert!(m.solve(1)?.is_empty());
        m.rules[1].set.push((2, 1));
        assert!(m.solve(1).is_err());
        assert_eq!(m.step(&m.initial, 1), None);
        Ok(())
    }
}

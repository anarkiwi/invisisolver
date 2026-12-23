//! Compile pure countdown updates, keeping callback execution in the VM.
use anyhow::{Context, Result, ensure};
use egg::{Pattern, Runner, Searcher, StopReason, SymbolLang};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize, Debug)]
pub(super) struct Timer {
    enabled: usize,
    countdown: usize,
    callback: usize,
    step: u16,
    threshold: i16,
}

fn word(mem: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([mem[at], mem[at + 1]])
}

#[derive(Default)]
pub(super) struct Clock {
    pub eclasses: usize,
    pub enodes: usize,
    pub iterations: usize,
    rows: Vec<Timer>,
}

impl Clock {
    pub fn compile(rows: Vec<Timer>, size: usize) -> Result<Self> {
        if rows.is_empty() {
            return Ok(Self::default());
        }
        let mut runner = Runner::<SymbolLang, (), ()>::default();
        for row in &rows {
            let Timer {
                enabled,
                countdown,
                callback,
                step,
                threshold,
            } = *row;
            ensure!(
                [enabled, countdown, callback]
                    .iter()
                    .all(|&a| a < size.saturating_sub(1))
                    && step > 0
                    && step <= 32767
                    && threshold >= 0,
                "invalid countdown"
            );
            let x = format!("(select mem {countdown})");
            let update = format!("(store mem {countdown} (bvsub {x} (literal {step})))");
            let expr = format!("(bvsle (repeat n {x} (select {update} {countdown})) {threshold})")
                .parse()?;
            runner = runner.with_expr(&expr);
        }
        let result = runner.run(&crate::ir::words::rewrites()?);
        ensure!(
            matches!(result.stop_reason, Some(StopReason::Saturated)),
            "incomplete saturation"
        );
        let graph = &result.egraph;
        let form: Pattern<SymbolLang> =
            "(bvsle (bvadd (select mem ?address) (bvmul n (bvneg (literal ?stride)))) ?limit)"
                .parse()?;
        let mut extracted = Vec::new();
        for (mut row, &root) in rows.into_iter().zip(&result.roots) {
            let matches = form
                .search_eclass(graph, graph.find(root))
                .context("non-affine clock")?;
            let binding = &matches.substs[0];
            let literal = |name: &str| -> Result<usize> {
                let id = binding[name.parse()?];
                graph[id]
                    .nodes
                    .iter()
                    .find_map(|n| n.op.as_str().parse().ok())
                    .context("missing literal")
            };
            row.countdown = literal("?address")?;
            row.step = literal("?stride")?.try_into()?;
            row.threshold = literal("?limit")?.try_into()?;
            extracted.push(row);
        }
        Ok(Self {
            eclasses: graph.number_of_classes(),
            enodes: graph.total_size(),
            iterations: result.iterations.len(),
            rows: extracted,
        })
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn key(&self, m: &[u8]) -> Vec<(usize, u16, u16)> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| word(m, r.enabled) != 0)
            .map(|(i, r)| (i, word(m, r.callback), word(m, r.countdown)))
            .collect()
    }

    pub fn next(&self, m: &[u8]) -> Option<(usize, u16)> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let x = word(m, r.countdown);
                (word(m, r.enabled) != 0 && x > 0 && x <= 32767).then(|| {
                    (
                        usize::from(x.saturating_sub(r.threshold as u16).div_ceil(r.step).max(1)),
                        i,
                    )
                })
            })
            .min()
            .map(|(n, i)| (n, word(m, self.rows[i].callback)))
    }

    pub fn consistent(&self, prev: &[u8], now: &[u8]) -> bool {
        self.rows.iter().all(|r| {
            let x = word(prev, r.countdown);
            let active = word(prev, r.enabled) != 0;
            active == (word(now, r.enabled) != 0)
                && (!active
                    || (word(prev, r.callback) == word(now, r.callback)
                        && ((x as i16) <= 0 || word(now, r.countdown) == x.wrapping_sub(r.step))))
        })
    }
}

#[derive(Default)]
pub(super) struct Stats {
    pub macros: usize,
    pub wait_probes: usize,
    pub boundaries: usize,
    pub divergences: usize,
    pub temporal_splits: usize,
    pub callbacks: BTreeSet<u16>,
    pub first_event: Vec<String>,
    pub first_move: Vec<String>,
    pub first_event_changes: Vec<(String, u64, u64)>,
    pub source: Option<usize>,
}

pub(super) fn changes(
    fields: &std::collections::BTreeMap<String, super::Field>,
    old: &[u8],
    new: &[u8],
) -> Vec<(String, u64, u64)> {
    fields
        .iter()
        .filter(|(k, _)| k.starts_with("attribute:") || k.starts_with("parent:"))
        .filter_map(|(k, f)| {
            let (a, b) = (f.read(old), f.read(new));
            (a != b).then(|| (k.clone(), a, b))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(step: u16, threshold: i16) -> Timer {
        Timer {
            enabled: 0,
            countdown: 2,
            callback: 4,
            step,
            threshold,
        }
    }
    #[test]
    fn first_crossing() -> Result<()> {
        let mut m = [0, 1, 0, 0, 0, 7];
        for (step, t) in [(1, 0), (3, 0), (40, 1), (32767, 32767)] {
            let clock = Clock::compile(vec![row(step, t)], m.len())?;
            assert!(clock.enodes > clock.eclasses);
            for start in 1..=i16::MAX {
                m[2..4].copy_from_slice(&start.to_be_bytes());
                let (n, id) = clock.next(&m).unwrap();
                assert_eq!(id, 7);
                let last = i64::from(start) - (n as i64) * i64::from(step);
                assert!(last <= i64::from(t) && last >= i64::from(i16::MIN));
                assert!(n == 1 || last + i64::from(step) > i64::from(t));
            }
        }
        assert!(Clock::compile(vec![row(0, 0)], m.len()).is_err());
        assert!(Clock::compile(vec![row(1, 0)], 5).is_err());
        Ok(())
    }
    #[test]
    fn interruptions() -> Result<()> {
        let c = Clock::compile(vec![row(3, 0)], 6)?;
        let before = [0, 1, 0, 7, 0, 9];
        let after = [0, 1, 0, 4, 0, 9];
        assert!(c.consistent(&before, &after));
        assert_ne!(c.key(&before), c.key(&after));
        for at in [1, 3, 5] {
            let mut changed = after;
            changed[at] = 0;
            assert!(!c.consistent(&before, &changed));
        }
        assert_eq!(c.next(&[0, 1, 255, 255, 0, 9]), None);
        assert_eq!(c.next(&[0, 0, 0, 7, 0, 9]), None);
        Ok(())
    }
}

//! Static prerequisites and live threats for ranking grounded actions.
use super::{Index, Leaf, View, Vm};
use crate::goal::{Compare, global};
use std::collections::{BTreeSet, HashMap, VecDeque};

impl Index {
    pub(crate) fn requirements(&self, fact: &Leaf, via: Option<&Leaf>) -> BTreeSet<Leaf> {
        // Intern only the reachable subgraph. Verb aliases share a guard list.
        let mut facts = vec![fact];
        let mut ids = HashMap::from([(fact, 0)]);
        let mut choices = Vec::new();
        while choices.len() < facts.len() {
            let i = choices.len();
            let mut alternatives = BTreeSet::new();
            for &writer in self.producers.get(facts[i]).into_iter().flatten() {
                let guards = self.writers[writer].guards.as_slice();
                if i == 0 && via.is_some_and(|g| !guards.contains(g)) {
                    continue;
                }
                if guards.is_empty() {
                    alternatives.clear();
                    break;
                }
                alternatives.insert(guards);
            }
            let mut rows = Vec::new();
            for guards in alternatives {
                let mut row = Vec::new();
                for guard in guards {
                    row.push(*ids.entry(guard).or_insert_with(|| {
                        facts.push(guard);
                        facts.len() - 1
                    }));
                }
                rows.push(row);
            }
            choices.push(rows);
        }

        // Each closure contains its own fact and the intersection across
        // writers of the unions of their guard closures. Start at the least
        // solution and propagate growth only to writers using that guard.
        let n = facts.len();
        let mut users = vec![vec![]; n];
        let mut closure = vec![vec![0u64; n.div_ceil(64)]; n];
        for (i, rows) in choices.iter().enumerate() {
            closure[i][i / 64] |= 1 << (i % 64);
            for &guard in rows.iter().flatten() {
                users[guard].push(i);
            }
        }
        let mut queue: VecDeque<_> = (0..n).rev().collect();
        let mut queued = vec![true; n];
        while let Some(i) = queue.pop_front() {
            queued[i] = false;
            let mut changed = false;
            for word in 0..closure[i].len() {
                let common = choices[i]
                    .iter()
                    .map(|row| row.iter().fold(0, |bits, &g| bits | closure[g][word]))
                    .reduce(|a, b| a & b)
                    .unwrap_or(0);
                if common & !closure[i][word] != 0 {
                    closure[i][word] |= common;
                    changed = true;
                }
            }
            if changed {
                for &user in &users[i] {
                    if !queued[user] {
                        queue.push_back(user);
                        queued[user] = true;
                    }
                }
            }
        }
        facts
            .into_iter()
            .enumerate()
            .skip(1)
            .filter(|(i, _)| closure[0][i / 64] & (1 << (i % 64)) != 0)
            .map(|(_, f)| f.clone())
            .collect()
    }

    pub(super) fn command_effects(&self) -> Vec<Vec<(usize, Leaf)>> {
        let mut effects = vec![vec![]; self.commands.len()];
        for (effect, writers) in &self.producers {
            for &w in writers {
                effects[self.writers[w].command].push((w, effect.clone()));
            }
        }
        effects
    }

    // A counter transition must match both ends of a grounded guarded write.
    pub(crate) fn advances_counter<'a>(
        &self,
        command: usize,
        before: &crate::vm::State,
        vm: &Vm,
        mut targets: impl Iterator<Item = &'a Leaf>,
    ) -> bool {
        targets.any(|fact| {
            let Leaf::Global(slot, Compare::Eq, target) = *fact else {
                return false;
            };
            if slot == 0 {
                return false;
            }
            let at = crate::objects::globals(vm.memory()) as u32 + 2 * u32::from(slot);
            let Some(raw) = before.snapshot().word(&vm.game.program, at) else {
                return false;
            };
            let (old, value) = (raw as i16, global(vm.memory(), slot));
            if !(old < value && value <= target || old > value && value >= target) {
                return false;
            }
            let guard = Leaf::Global(slot, Compare::Eq, old);
            let effect = Leaf::Global(slot, Compare::Eq, value);
            self.effects[command].iter().any(|(writer, write)| {
                *write == effect && self.writers[*writer].guards.contains(&guard)
            })
        })
    }

    pub(crate) fn threats(&self, vm: &Vm, id: usize, protected: &BTreeSet<Leaf>) -> BTreeSet<Leaf> {
        let view = View {
            vm,
            text: "",
            visited: &BTreeSet::new(),
            ended: false,
        };
        let mut threatened = BTreeSet::new();
        for (w, effect) in &self.effects[id] {
            if self.writers[*w].guards.iter().all(|g| g.holds(&view)) {
                threatened.extend(
                    protected
                        .iter()
                        .filter(|f| Self::conflicts(f, effect) && f.holds(&view))
                        .cloned(),
                );
            }
        }
        threatened
    }

    pub(crate) fn conflicts(a: &Leaf, b: &Leaf) -> bool {
        use Leaf::*;
        match (a, b) {
            (Parent(i, x), Parent(j, y)) => i == j && x != y,
            (Flag(i, k, x), Flag(j, l, y)) => (i, k) == (j, l) && x != y,
            (Room(x), Room(y)) => x != y,
            (Prompt(x), Prompt(y)) => x != y,
            (Global(i, p, x), Global(j, q, y)) if i == j => disjoint(*p, *x, *q, *y),
            (Property(i, k, p, x), Property(j, l, q, y)) if (i, k) == (j, l) => {
                disjoint(*p, *x, *q, *y)
            }
            (Clock(p, x), Clock(q, y)) => disjoint(*p, *x, *q, *y),
            _ => false,
        }
    }
}

fn disjoint(p: Compare, x: i16, q: Compare, y: i16) -> bool {
    use Compare::*;
    let (mut lo, mut hi) = (i32::from(i16::MIN), i32::from(i16::MAX));
    for (op, n) in [(p, i32::from(x)), (q, i32::from(y))] {
        match op {
            Eq => {
                lo = lo.max(n);
                hi = hi.min(n);
            }
            Ne => {}
            Lt => hi = hi.min(n - 1),
            Le => hi = hi.min(n),
            Gt => lo = lo.max(n + 1),
            Ge => lo = lo.max(n),
        }
    }
    lo > hi || lo == hi && (!p.holds(lo as i16, x) || !q.holds(lo as i16, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Writer;
    use Compare::*;

    fn index(rules: Vec<(usize, Vec<Leaf>, Leaf)>) -> Index {
        let mut index = Index {
            commands: vec!["first".into(), "second".into()],
            timers: vec![],
            protections: Default::default(),
            world: Default::default(),
            writers: vec![],
            effects: vec![],
            producers: HashMap::new(),
        };
        for (command, guards, effect) in rules {
            index
                .producers
                .entry(effect)
                .or_default()
                .push(index.writers.len());
            index.writers.push(Writer { command, guards });
        }
        index.effects = index.command_effects();
        index
    }

    #[test]
    fn alternative_writers_share_indirect_requirements() {
        let f = |n| Leaf::Global(n, Eq, 1);
        let plan = index(vec![
            (0, vec![f(1)], f(0)),
            (1, vec![f(2)], f(0)),
            (0, vec![f(3), f(4)], f(1)),
            (0, vec![f(5)], f(2)),
            (0, vec![f(3)], f(5)),
            (0, vec![f(6)], f(3)),
            (0, vec![f(3)], f(6)),
        ]);
        assert_eq!(plan.requirements(&f(0), None), BTreeSet::from([f(3), f(6)]));
        assert_eq!(
            plan.requirements(&f(0), Some(&f(1))),
            BTreeSet::from([f(1), f(3), f(4), f(6)])
        );
        assert!(plan.requirements(&f(0), Some(&f(5))).is_empty());
        assert_eq!(plan.requirements(&f(3), None), BTreeSet::from([f(6)]));
    }

    #[test]
    fn unguarded_writer_breaks_chain_across_machine_words() {
        let f = |n| Leaf::Global(n, Eq, 0);
        let mut rules: Vec<_> = (0..100).map(|n| (0, vec![f(n + 1)], f(n))).collect();
        rules.push((1, vec![], f(70)));
        assert_eq!(
            index(rules).requirements(&f(0), None),
            (1..=70).map(f).collect()
        );
    }

    #[test]
    fn contradiction_requires_disjoint_values_of_the_same_field() {
        for (a, b, expected) in [
            (Leaf::Parent(2, 4), Leaf::Parent(2, 3), true),
            (Leaf::Parent(2, 4), Leaf::Parent(1, 3), false),
            (Leaf::Flag(2, 4, true), Leaf::Flag(2, 4, false), true),
            (Leaf::Flag(2, 4, true), Leaf::Flag(2, 3, false), false),
            (
                Leaf::Property(1, 2, Lt, 4),
                Leaf::Property(1, 2, Gt, 3),
                true,
            ),
            (
                Leaf::Property(1, 2, Eq, 4),
                Leaf::Property(1, 3, Ne, 4),
                false,
            ),
            (Leaf::Global(2, Ne, 0), Leaf::Global(2, Eq, 0), true),
            (Leaf::Global(2, Ge, 4), Leaf::Global(2, Le, 4), false),
            (Leaf::Global(2, Ge, 4), Leaf::Global(3, Le, 3), false),
            (
                Leaf::Global(2, Ne, i16::MIN),
                Leaf::Global(2, Le, i16::MIN),
                true,
            ),
            (Leaf::Global(2, Gt, i16::MAX), Leaf::Global(2, Ne, 2), true),
            (Leaf::Clock(Le, 2), Leaf::Clock(Ge, 3), true),
            (Leaf::Room("A".into()), Leaf::Room("B".into()), true),
            (Leaf::Prompt(1), Leaf::Prompt(2), true),
        ] {
            assert_eq!(Index::conflicts(&a, &b), expected, "{a:?}, {b:?}");
            assert_eq!(Index::conflicts(&b, &a), expected, "{b:?}, {a:?}");
        }
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn threats_use_only_applicable_writes_and_held_facts() -> anyhow::Result<()> {
        let story = std::fs::read("target/world.z3")?;
        let mut vm = crate::goal::boot(&story, 1)?;
        crate::begin(&mut vm, &[])?;
        let score = |n| Leaf::Global(1, Eq, n);
        let turns = |n| Leaf::Global(2, Eq, n);
        let plan = index(vec![
            (0, vec![turns(0)], score(1)),
            (0, vec![score(1)], turns(1)),
            (1, vec![], turns(2)),
        ]);
        let protected = BTreeSet::from([score(0), score(2), turns(0), Leaf::Global(1, Ge, 0)]);
        assert_eq!(plan.threats(&vm, 0, &protected), BTreeSet::from([score(0)]));
        assert_eq!(plan.threats(&vm, 1, &protected), BTreeSet::from([turns(0)]));
        Ok(())
    }
}

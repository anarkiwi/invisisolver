//! Route contributors to a recovered child sum when it feeds a winning global.
use super::*;
use crate::{
    objects,
    plan::{self, Sum},
};

pub(super) struct Aggregate {
    sum: Sum,
    targets: Vec<(goal::Compare, i16)>,
    items: Vec<u16>,
}

pub(super) type Rank = (i32, bool, Reverse<usize>, i16);

type Steps = HashMap<(u16, u16, u16, u16, usize), i32>;

#[derive(Default)]
pub(super) struct Routes {
    best: HashMap<Vec<usize>, Steps>,
}

impl Aggregate {
    pub(super) fn candidates(ir: &Value, vm: &Vm, win: &[Leaf]) -> Vec<Self> {
        let count = vm.game.objects();
        plan::sums(ir)
            .into_iter()
            .filter_map(|sum| {
                use goal::Compare::*;
                if sum.container > count {
                    return None;
                }
                let targets: Vec<_> = win
                    .iter()
                    .filter_map(|l| match *l {
                        Leaf::Global(slot, op @ (Eq | Ge | Gt), n) if slot == sum.slot => {
                            Some((op, n))
                        }
                        _ => None,
                    })
                    .collect();
                if targets.is_empty() {
                    return None;
                }
                let items = (1..=count)
                    .filter(|&id| {
                        id != sum.container
                            && objects::property(vm.memory(), id, sum.property).is_some()
                    })
                    .collect();
                Some(Self {
                    sum,
                    targets,
                    items,
                })
            })
            .collect()
    }

    pub(super) fn placements(&self) -> impl Iterator<Item = Leaf> + '_ {
        self.items
            .iter()
            .map(|&i| Leaf::Parent(i, self.sum.container))
    }

    fn values(&self, mem: &[u8]) -> impl Iterator<Item = (u16, i16)> {
        self.items
            .iter()
            .copied()
            .filter_map(|id| Some((id, objects::property(mem, id, self.sum.property)?)))
    }

    fn deposited(&self, mem: &[u8]) -> i32 {
        self.values(mem)
            .filter(|&(id, _)| objects::parent(mem, id) == self.sum.container)
            .map(|(_, v)| i32::from(v))
            .sum()
    }

    pub(super) fn report(&self, mem: &[u8]) -> Value {
        let base = goal::global(mem, self.sum.base);
        let value = goal::global(mem, self.sum.slot);
        let deposited = self.deposited(mem);
        let items = self
            .values(mem)
            .filter(|&(id, v)| v > 0 && objects::parent(mem, id) == self.sum.container)
            .collect::<BTreeMap<_, _>>();
        json!({"sum":self.sum,"contributors":self.values(mem).filter(|&(_,v)|v>0).count(),
            "items":items,"base":base,"deposited":deposited,"value":value,
            "consistent":base.wrapping_add(deposited as i16)==value})
    }
}

impl Routes {
    pub(super) fn offers(
        &mut self,
        totals: &[Aggregate],
        index: &Index,
        view: &View,
        left: usize,
    ) -> BTreeMap<usize, Rank> {
        let mut offers = BTreeMap::new();
        if totals.is_empty() {
            return offers;
        }
        let mem = view.vm.memory();
        let active = index
            .protections
            .activations
            .iter()
            .enumerate()
            .filter_map(|(i, (held, on))| (held.holds(view) && on.holds(view)).then_some(i))
            .collect();
        let best = self.best.entry(active).or_default();
        for total in totals {
            let sum = &total.sum;
            let value = goal::global(mem, sum.slot);
            if !total
                .targets
                .iter()
                .any(|&(op, n)| value <= n && !op.holds(value, n))
            {
                continue;
            }
            let deposited = total.deposited(mem);
            for (item, points) in total.values(mem) {
                let holder = objects::parent(mem, item);
                if points <= 0 || holder == sum.container || holder == 0 {
                    continue;
                }
                let target = Leaf::Parent(item, sum.container);
                for path in index.world.routes(mem, &target, left) {
                    let Some(&cmd) = path.first() else { continue };
                    let key = (
                        item,
                        sum.container,
                        holder,
                        goal::global(mem, 0) as u16,
                        cmd,
                    );
                    if best.get(&key).is_some_and(|&old| old >= deposited) {
                        continue;
                    }
                    best.insert(key, deposited);
                    let rank = (
                        deposited,
                        index.world.actor(holder),
                        Reverse(path.len()),
                        points,
                    );
                    let old = offers.entry(cmd).or_insert(rank);
                    *old = rank.max(*old);
                }
            }
        }
        offers
    }
}

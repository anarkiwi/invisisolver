//! Recover a route blocked by an ordinary closed door.
use super::*;
use std::collections::VecDeque;

fn gates(
    ir: &Value,
    from: u16,
    to: u16,
    open_bit: u8,
    closed: impl Fn(u16) -> bool,
) -> Vec<(u16, u16)> {
    let mut exits = BTreeMap::<u16, BTreeSet<_>>::new();
    let mut reverse = BTreeMap::<u16, BTreeSet<_>>::new();
    let mut doors = BTreeSet::new();
    let id = |v: &Value| u16::try_from(v.as_u64()?).ok();
    for e in ir["exits"]["exits"].as_array().into_iter().flatten() {
        let (Some(a), Some(b)) = (id(&e["object"]), id(&e["to"])) else {
            continue;
        };
        reverse.entry(b).or_default().insert(a);
        let attr = &e["attribute"];
        if attr["set"] == true
            && attr["number"] == open_bit
            && let Some(obj) = id(&attr["object"])
            && closed(obj)
        {
            doors.insert((a, b, obj));
        } else {
            exits.entry(a).or_default().insert(b);
        }
    }
    let distances = |room: u16, graph: &BTreeMap<u16, BTreeSet<u16>>| {
        let mut dist = BTreeMap::from([(room, 0usize)]);
        let mut queue = VecDeque::from([room]);
        while let Some(v) = queue.pop_front() {
            let d = dist[&v] + 1;
            for &n in graph.get(&v).into_iter().flatten() {
                if let std::collections::btree_map::Entry::Vacant(e) = dist.entry(n) {
                    e.insert(d);
                    queue.push_back(n);
                }
            }
        }
        dist
    };
    let start = distances(from, &exits);
    let end = distances(to, &reverse);
    let ranked: BTreeSet<_> = doors
        .into_iter()
        .filter_map(|(a, b, obj)| {
            (!start.contains_key(&b)).then_some((start.get(&a)? + end.get(&b)?, a, obj))
        })
        .collect();
    ranked.into_iter().map(|(_, a, obj)| (a, obj)).collect()
}

impl Planner<'_> {
    pub(super) fn portal(&mut self, to: u16) -> Result<()> {
        let bit = self.model.actions.open_bit;
        for (at, door) in gates(self.ir, self.room(), to, bit, |id| {
            (1..=self.vm.game.objects()).contains(&id) && !self.flag(id, bit)
        }) {
            let saved = self.checkpoint();
            if self.direct(at).is_ok()
                && self.set(door, bit, true).is_ok()
                && self.direct(to).is_ok()
            {
                return Ok(());
            }
            self.restore(&saved);
        }
        bail!(
            "no open route from {} to {}",
            self.vm.name(self.room()),
            self.vm.name(to)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_door_can_be_opened_from_either_side() {
        let ir = json!({"exits":{"exits":[
            {"object":1,"to":2},{"object":2,"to":1},
            {"object":2,"to":3,"attribute":{"object":9,"number":7,"set":true}},
            {"object":3,"to":2,"attribute":{"object":9,"number":7,"set":true}},
            {"object":2,"to":4,"attribute":{"object":8,"number":7,"set":true}}
        ]}});
        assert_eq!(gates(&ir, 1, 3, 7, |_| true), [(2, 9)]);
        assert_eq!(gates(&ir, 3, 1, 7, |_| true), [(3, 9)]);
        assert!(gates(&ir, 1, 3, 7, |_| false).is_empty());
    }
}

//! Backward relevance over the current VM object tree and guarded ZIL effects.
use super::{Plan, Vm, parent, syntax};
use crate::{
    dis::{Routine, literal},
    relations::Attribute,
};
use anyhow::Result;
use encrusted_heart::instruction::{Opcode::*, Operand::Variable};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) fn destinations(
    story: &[u8],
    vm: &Vm,
    base: usize,
    count: usize,
) -> Vec<(u8, Vec<Attribute>)> {
    let mut paths = Vec::new();
    let high = usize::from(u16::from_be_bytes([story[4], story[5]]));
    if base < high || story.get(base).is_none_or(|&locals| locals > 15) {
        return paths;
    }
    let routine = Routine::decode(vm, story, base, &mut Vec::new());
    for ins in routine.code.values() {
        if let (OP1_139, [dest]) = (ins.opcode, ins.operands.as_slice())
            && let Some(to) = literal(dest).and_then(|v| u8::try_from(v).ok())
        {
            let mut conditions = Vec::new();
            for (test, set) in routine.guards(ins.addr) {
                if let (OP2_10, [obj, attr]) = (test.opcode, test.operands.as_slice())
                    && let Some(id) = literal(obj).and_then(|v| u8::try_from(v).ok())
                    && id > 0
                    && usize::from(id) < count
                    && let Some(bit) = literal(attr).filter(|&a| a < 32)
                {
                    conditions.push(Attribute {
                        id,
                        mask: 1 << (31 - bit),
                        set,
                    });
                }
            }
            paths.push((to, conditions));
        }
    }
    paths
}

type Bit = (u32, bool);

struct Writer {
    form: String,
    guards: Vec<Bit>,
}

#[derive(Default)]
pub(super) struct Operators {
    open: Option<u32>,
    writers: BTreeMap<Bit, Vec<Writer>>,
}

pub(crate) fn open_mask(story: &[u8], vm: &Vm) -> Result<Option<u32>> {
    let tables = syntax::parse(story, vm.entries())?;
    Ok(Operators::read(story, vm, &tables, false).open)
}

impl Operators {
    pub(super) fn read(story: &[u8], vm: &Vm, tables: &syntax::Tables<'_>, semantic: bool) -> Self {
        let mut forms = BTreeMap::<usize, BTreeSet<_>>::new();
        for &(verb, row) in &tables.rows {
            if row[0] == 1
                && let Some(form) = tables.template(verb, &row)
            {
                forms
                    .entry(tables.actions[row[7] as usize])
                    .or_default()
                    .insert(form);
            }
        }
        let mut effects = BTreeMap::<(u8, Bit), Vec<Writer>>::new();
        let mut opens = BTreeSet::new();
        let mut closes = BTreeSet::new();
        let lifted = semantic
            .then(|| {
                crate::ir::operators(vm, story, &forms.keys().copied().collect::<Vec<_>>()).ok()
            })
            .flatten()
            .unwrap_or_default();
        for (base, forms) in forms {
            let rules = lifted
                .get(&base)
                .cloned()
                .unwrap_or_else(|| direct_writers(vm, story, base));
            for &crate::ir::Writer {
                slot,
                mask,
                set,
                ref guards,
            } in &rules
            {
                if set && forms.contains("open <direct>") {
                    opens.insert((slot, mask));
                }
                if !set && forms.contains("close <direct>") {
                    closes.insert((slot, mask));
                }
                for form in &forms {
                    effects
                        .entry((slot, (mask, set)))
                        .or_default()
                        .push(Writer {
                            form: form.clone(),
                            guards: guards.clone(),
                        });
                }
            }
        }
        let mut pairs = opens.intersection(&closes);
        let Some(&(direct, mask)) = pairs.next() else {
            return Self::default();
        };
        if pairs.next().is_some() {
            return Self::default();
        }
        let writers = effects
            .into_iter()
            .filter_map(|((slot, bit), rules)| (slot == direct).then_some((bit, rules)))
            .collect();
        Self {
            open: Some(mask),
            writers,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Need {
    Inside(u8, u8),
    At(u8, u8),
    Access(u8, u8),
    Open(u8, u8),
    Flag(u8, Attribute),
}

impl Plan {
    // An alternate first step must have a continuation that avoids the departure room.
    fn detour(&self, from: usize, first: u8, target: u8, remaining: usize) -> bool {
        let mut seen = [false; 256];
        seen[from] = true;
        let mut queue = std::collections::VecDeque::from([(first, 1)]);
        while let Some((room, cost)) = queue.pop_front() {
            if room == target {
                return true;
            }
            let i = room as usize;
            if seen[i] || cost + usize::from(self.distance[target as usize][i]) > remaining {
                continue;
            }
            seen[i] = true;
            queue.extend(self.exits[i].iter().map(|edge| (edge.to, cost + 1)));
        }
        false
    }

    pub(super) fn regress(
        &self,
        ops: &Operators,
        names: &[Vec<String>],
        mem: &[u8],
        remaining: usize,
        commands: &mut Vec<String>,
    ) -> usize {
        use Need::*;
        let mut pending = Vec::new();
        let mut deferred = usize::MAX;
        for &(item, dest) in &self.targets {
            if parent(mem, item) == dest {
                continue;
            }
            if !self.joint
                && let Some((_, _, cost)) = self.trip(mem, item, dest)
                && cost > remaining
            {
                deferred = deferred.min(cost);
                continue;
            }
            pending.push(Inside(item, dest));
        }
        for &actor in self.actors.keys() {
            pending.extend(self.attributes.iter().map(|&attr| Flag(actor, attr)));
        }
        let mut seen = HashSet::new();
        let mut wanted = HashSet::new();
        let nouns = |item: u8| &names[item as usize];
        let room = |id: u8| !self.distance[id as usize].is_empty();
        while let Some(need) = pending.pop() {
            if !seen.insert(need) {
                continue;
            }
            let mut unary = |actor: u8, item: u8, form: &str| {
                for noun in nouns(item) {
                    wanted.insert(format!(
                        "{}{}",
                        self.actors[&actor],
                        form.replace("<direct>", noun)
                    ));
                }
            };
            match need {
                Inside(item, dest) => {
                    let owner = parent(mem, item);
                    if owner == dest {
                        continue;
                    }
                    if self.actors.contains_key(&item) {
                        pending.push(At(item, dest));
                    } else if self.actors.contains_key(&dest) {
                        pending.push(Access(dest, item));
                        if self.actors.contains_key(&owner) {
                            unary(owner, item, "drop <direct>");
                        }
                        for form in &self.take {
                            unary(dest, item, form);
                        }
                    } else if self.actors.contains_key(&owner) {
                        pending.push(Access(owner, dest));
                        if room(dest) {
                            if parent(mem, owner) == dest {
                                unary(owner, item, "drop <direct>");
                            }
                        } else {
                            pending.push(Open(owner, dest));
                            for form in &self.put {
                                for noun in nouns(dest) {
                                    unary(owner, item, &form.replace("<indirect>", noun));
                                }
                            }
                        }
                    } else {
                        pending.extend(self.actors.keys().map(|&actor| Inside(item, actor)));
                    }
                }
                At(actor, target) => {
                    let from = parent(mem, actor) as usize;
                    if !room(target) || from == target as usize {
                        continue;
                    }
                    let dist = &self.distance[target as usize];
                    for edge in &self.exits[from] {
                        if dist[edge.to as usize] < dist[from]
                            || (self.detours && self.detour(from, edge.to, target, remaining))
                        {
                            wanted.insert(format!("{}{}", self.actors[&actor], edge.command));
                            pending.extend(edge.guards.iter().map(|&attr| Flag(actor, attr)));
                            if let Some(door) = edge.door {
                                pending.push(Open(actor, door));
                            }
                        }
                    }
                }
                Access(actor, item) => {
                    if room(item) {
                        pending.push(At(actor, item));
                    } else {
                        let container = parent(mem, item);
                        if container == 0 || container == actor {
                            continue;
                        }
                        if !room(container) && !self.actors.contains_key(&container) {
                            pending.push(Open(actor, container));
                        }
                        pending.push(Access(actor, container));
                    }
                }
                Open(actor, item) => {
                    if let Some(mask) = ops.open {
                        pending.push(Flag(
                            actor,
                            Attribute {
                                id: item,
                                mask,
                                set: true,
                            },
                        ));
                    } else {
                        unary(actor, item, "open <direct>");
                    }
                }
                Flag(actor, attr) => {
                    if attr.holds(mem) {
                        continue;
                    }
                    pending.push(Access(actor, attr.id));
                    if let Some(rules) = ops.writers.get(&(attr.mask, attr.set)) {
                        for rule in rules {
                            unary(actor, attr.id, &rule.form);
                            for &(mask, set) in &rule.guards {
                                if ops.writers.contains_key(&(mask, set)) {
                                    pending.push(Flag(
                                        actor,
                                        Attribute {
                                            id: attr.id,
                                            mask,
                                            set,
                                        },
                                    ));
                                }
                            }
                        }
                    } else if attr.set && self.attributes.contains(&attr) {
                        unary(actor, attr.id, "light <direct>");
                    }
                }
            }
        }
        commands.retain(|command| wanted.contains(command));
        deferred
    }
}

fn direct_writers(vm: &Vm, story: &[u8], base: usize) -> Vec<crate::ir::Writer> {
    let mut rules = Vec::new();
    let routine = Routine::decode(vm, story, base, &mut Vec::new());
    for ins in routine.code.values() {
        let (OP2_11 | OP2_12, [Variable(slot @ 16..), arg]) = (ins.opcode, ins.operands.as_slice())
        else {
            continue;
        };
        let Some(attr) = literal(arg).filter(|&a| a < 32) else {
            continue;
        };
        let mask = 1 << (31 - attr);
        let set = ins.opcode == OP2_11;
        let guards = routine
            .guards(ins.addr)
            .into_iter()
            .filter_map(|(test, value)| {
                let (OP2_10, [Variable(v), bit]) = (test.opcode, test.operands.as_slice()) else {
                    return None;
                };
                let bit = literal(bit)?;
                (*v == *slot && bit < 32).then(|| (1 << (31 - bit), value))
            })
            .collect::<Vec<_>>();
        rules.push(crate::ir::Writer {
            slot: *slot - 16,
            mask,
            set,
            guards,
        });
    }
    rules
}

#[cfg(test)]
mod tests {
    use crate::{Goal, solve};
    use anyhow::Result;

    fn plan(game: &str, goal: &str, depth: usize, generator: &str) -> Result<Vec<String>> {
        let story = std::fs::read(format!("target/{game}.z3"))?;
        solve(
            &story,
            Goal::parse(goal)?,
            depth,
            1,
            [
                "--graph",
                "--subgoals",
                "--frotz",
                "--states=1000",
                generator,
            ]
            .map(String::from)
            .into(),
        )
    }

    #[test]
    fn semantic_joint_goal() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let vm = crate::machine(&story, 1);
        let tables = crate::syntax::parse(&story, vm.entries())?;
        let handlers = tables
            .rows
            .iter()
            .filter_map(|&(verb, row)| {
                let form = tables.template(verb, &row)?;
                matches!(form.as_str(), "open <direct>" | "close <direct>")
                    .then_some(tables.actions[row[7] as usize])
            })
            .collect::<Vec<_>>();
        let writers = crate::ir::operators(&vm, &story, &handlers)?;
        let mask = super::open_mask(&story, &vm)?.unwrap();
        for set in [false, true] {
            assert!(
                writers
                    .values()
                    .flatten()
                    .any(|w| w.mask == mask && w.set == set)
            );
        }
        let goal = "state=closed(small mailbox);carry(leaflet)";
        let route = solve(
            &story,
            Goal::parse(goal)?,
            3,
            1,
            ["--graph", "--semantic", "--frotz", "--states=1000", "--zil"]
                .map(String::from)
                .into(),
        )?;
        assert_eq!(route, plan("zork1", goal, 3, "--zil")?);
        Ok(())
    }

    #[test]
    fn restore_a_goal_after_using_its_inverse() -> Result<()> {
        let goal = "state=closed(small mailbox);carry(leaflet)";
        let route = plan("zork1", goal, 3, "--zil")?;
        assert_eq!(
            route,
            plan(
                "zork1",
                "state=carry(leaflet);closed(small mailbox)",
                3,
                "--zil"
            )?
        );
        assert_eq!(
            route
                .iter()
                .map(|cmd| cmd.split_whitespace().next().unwrap())
                .collect::<Vec<_>>(),
            ["open", "get", "close"]
        );
        assert_eq!(
            plan(
                "zork1",
                "state=open(small mailbox);carry(leaflet)",
                2,
                "--zil"
            )?,
            route[..2]
        );
        Ok(())
    }

    #[test]
    fn computed_destination_has_a_door_guard() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let vm = crate::machine(&story, 1);
        let names = crate::relations::Relations::parse(
            "trap door:Living Room;open(trap door)",
            &story,
            &vm,
            false,
        )?;
        let (_, room) = names.targets[0];
        let count = crate::novelty::World::read(&story)?.objects.len() / 9 + 1;
        let tables = crate::syntax::parse(&story, vm.entries())?;
        let paths = crate::grammar::properties(&story, crate::entry(&story, room))
            .filter_map(|(key, bytes)| {
                let [a, b, 0] = *bytes else { return None };
                tables.directions.get(&key)?;
                Some(2 * usize::from(u16::from_be_bytes([a, b])))
            })
            .flat_map(|base| super::destinations(&story, &vm, base, count));
        assert!(
            paths
                .into_iter()
                .any(|(to, guards)| vm.get_object_name(to.into()) == "Cellar"
                    && guards.contains(&names.attributes[0]))
        );
        Ok(())
    }

    #[test]
    fn shared_container_moves_with_the_actor() -> Result<()> {
        let route = plan(
            "zork1",
            "state=carry(brown sack);carry(clove of garlic);closed(brown sack)",
            8,
            "--zil",
        )?;
        assert_eq!(route.len(), 8);
        assert_eq!(route.iter().filter(|s| s.as_str() == "open bag").count(), 1);
        assert_eq!(route.last().unwrap(), "close bag");
        Ok(())
    }

    #[test]
    fn nested_pickup_and_return() -> Result<()> {
        let route = plan(
            "zork1",
            "state=carry(clove of garlic);at(West of House)",
            10,
            "--explore",
        )?;
        assert_eq!(route.len(), 9);
        assert!(route.iter().any(|s| s == "get garlic"));
        Ok(())
    }

    #[test]
    fn blocked_shortcut_requires_a_detour() -> Result<()> {
        let route = solve(
            &std::fs::read("target/zork1.z3")?,
            Goal::parse("in=platinum bar:trophy case")?,
            13,
            1,
            [
                "--graph",
                "--subgoals",
                "--frotz",
                "--explore",
                "--states=1000",
                "--from=tests/loud.txt",
                "--prompt-words=Inside the Barrow",
            ]
            .map(String::from)
            .into(),
        )?;
        assert_eq!(route.first().unwrap(), "echo");
        assert_eq!(route.last().unwrap(), "put bar in case");
        Ok(())
    }

    #[test]
    fn alternatives_share_a_horizon() -> Result<()> {
        let route = solve(
            &std::fs::read("target/zork1.z3")?,
            Goal::Deposit(1),
            12,
            1,
            ["--graph", "--subgoals", "--frotz", "--explore"]
                .map(String::from)
                .into(),
        )?;
        assert_eq!(route.len(), 12);
        assert_eq!(route.last().unwrap(), "put egg in case");
        Ok(())
    }

    #[test]
    fn two_carriers() -> Result<()> {
        let route = plan("suspended", "in=tres:Poet;quart:Sensa", 6, "--actors")?;
        for order in ["poet,get tres", "sensa,get quart"] {
            assert!(route.iter().any(|s| s == order));
        }
        Ok(())
    }

    #[test]
    fn drop_in_room() -> Result<()> {
        let route = plan(
            "zork1",
            "state=leaflet:West of House;closed(small mailbox)",
            4,
            "--zil",
        )?;
        assert!(route.iter().any(|s| s.starts_with("drop ")));
        Ok(())
    }
}

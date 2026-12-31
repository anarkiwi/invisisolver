//! Actor-specific routes and prompt-by-prompt verification of their first steps.
use super::super::coverage::Write;
use super::*;
use crate::goal::View;
use dezorkify::{Observer, Op, decode};
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct Crossings {
    pub(crate) writes: Option<Vec<Write>>,
    last: Option<(u32, u32, u8)>,
    tests: Vec<(u32, u32, u8)>,
}

impl Observer for Crossings {
    const MEMORY: bool = true;
    const FLOW: bool = true;

    fn write(&mut self, pc: u32, address: u32, size: u8, old: u16, new: u16) {
        if let Some(writes) = &mut self.writes
            && old != new
        {
            writes.push(Write {
                pc,
                at: address as usize,
                size,
                changed: old ^ new,
            });
        }
    }

    fn read(&mut self, pc: u32, address: u32, size: u8, value: u16) {
        self.last = (size == 1).then_some((pc, address, value as u8));
    }

    fn branch(&mut self, pc: u32, _: bool) {
        if let Some(read) = self.last.take()
            && pc == read.0
        {
            self.tests.push(read);
        }
    }

    fn reset(&mut self, _: u32) {
        *self = Self::default();
    }
}

impl Crossings {
    pub(crate) fn recording(enabled: bool) -> Self {
        Self {
            writes: enabled.then(Vec::new),
            ..Self::default()
        }
    }

    pub(super) fn observed_child(&self, vm: &Vm, holder: u16) -> Option<u16> {
        let layout = vm.game.program.story().layout();
        let mem = vm.memory();
        let at = objects::child_address(mem, holder);
        self.tests.iter().find_map(|&(pc, byte, child)| {
            (child != 0
                && byte as usize == at
                && decode(mem, layout, pc).is_ok_and(|op| op.op == Op::GetChild))
            .then_some(child.into())
        })
    }

    pub(crate) fn attributes(&self, vm: &Vm) -> BTreeSet<(u16, u8, bool)> {
        let mem = vm.memory();
        let layout = vm.game.program.story().layout();
        self.tests
            .iter()
            .filter_map(|&(pc, at, value)| {
                let op = decode(mem, layout, pc).ok()?;
                if op.op != Op::TestAttr {
                    return None;
                }
                let bit = u8::try_from(op.operands()[1].constant()?).ok()?;
                let id = objects::flag_object(mem, at as usize, bit, vm.game.objects())?;
                Some((id, bit, value & (128 >> (bit % 8)) != 0))
            })
            .collect()
    }

    fn tested(&self, vm: &Vm, (id, bit, set): Gate) -> bool {
        let mem = vm.memory();
        let byte = objects::flag_byte(mem, id, bit);
        self.tests.iter().any(|&(pc, at, value)| {
            at as usize == byte
                && (value & (128 >> (bit % 8)) != 0) != set
                && decode(mem, vm.game.program.story().layout(), pc).is_ok_and(|op| {
                    op.op == Op::TestAttr && op.operands()[1].constant() == Some(bit.into())
                })
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Request {
    actor: u16,
    from: u16,
    to: u16,
    cargo: u16,
}

#[derive(Clone)]
pub(crate) struct Step {
    request: Request,
    edge: usize,
    setup: Option<Leaf>,
    cost: usize,
    continuation: bool,
}

impl Step {
    pub(crate) fn actor(&self) -> u16 {
        self.request.actor
    }

    pub(crate) fn origin_room(&self) -> u16 {
        self.request.from
    }
}

#[derive(Default, serde::Serialize)]
struct Metrics {
    queries: usize,
    memo_hits: usize,
    cache_hits: usize,
    unreachable: usize,
    verified_steps: usize,
    vehicle_crossings: usize,
    failed_steps: usize,
    unsafe_steps: usize,
    gates_resolved: usize,
    observed_gates: usize,
    arrivals: usize,
    continuations: usize,
}

#[derive(Default)]
pub(super) struct Navigator {
    metrics: Metrics,
    incoming: HashMap<u16, Vec<u16>>,
    bounds: HashMap<u16, HashMap<u16, usize>>,
    verified: BTreeSet<(u16, u16, usize)>,
    paths: HashMap<Request, Vec<usize>>,
    // Only valid between observations at the same VM prompt.
    memo: HashMap<Request, Option<Vec<usize>>>,
    offers: BTreeMap<usize, Step>,
    missing: BTreeSet<Leaf>,
    blockers: BTreeMap<(u16, u16), BTreeSet<Leaf>>,
    visited: BTreeSet<u16>,
    repairs: BTreeSet<usize>,
    refused: Option<usize>,
    continuing: Option<Request>,
}

impl Navigator {
    fn bounds(&mut self, to: u16) -> &HashMap<u16, usize> {
        self.bounds.entry(to).or_insert_with(|| {
            let mut dist = HashMap::from([(to, 0)]);
            let mut queue = VecDeque::from([to]);
            while let Some(room) = queue.pop_front() {
                let next = dist[&room] + 1;
                for &source in self.incoming.get(&room).into_iter().flatten() {
                    if let std::collections::hash_map::Entry::Vacant(entry) = dist.entry(source) {
                        entry.insert(next);
                        queue.push_back(source);
                    }
                }
            }
            dist
        })
    }
}

impl World {
    pub(super) fn actor_room(&self, mem: &[u8], actor: u16) -> Option<u16> {
        if self.actors[&actor].prefix.is_empty() {
            Some(goal::global(mem, 0) as u16)
        } else {
            self.location(mem, actor).map(|p| p.0)
        }
    }

    pub(crate) fn local_exits(&self, mem: &[u8]) -> BTreeMap<usize, Step> {
        let mut exits = BTreeMap::new();
        for (&actor, person) in &self.actors {
            let Some(from) = self.actor_room(mem, actor) else {
                continue;
            };
            let Some(edges) = self.exits.get(&from) else {
                continue;
            };
            for (edge, exit) in edges.iter().enumerate() {
                let request = Request {
                    actor,
                    from,
                    to: exit.to,
                    cargo: 0,
                };
                if !self
                    .setup(mem, request, exit)
                    .is_ok_and(|steps| steps.is_empty())
                {
                    continue;
                }
                exits
                    .entry(person.commands[exit.direction])
                    .or_insert(Step {
                        request,
                        edge,
                        setup: None,
                        cost: 1,
                        continuation: false,
                    });
            }
        }
        exits
    }

    pub(crate) fn enable_navigation(&mut self) {
        let mut planner = Navigator::default();
        for (&from, edges) in &self.exits {
            for edge in edges {
                planner.incoming.entry(edge.to).or_default().push(from);
            }
        }
        self.navigation = Some(planner.into());
    }

    pub(crate) fn navigation_report(&self, atom: fn(&Leaf) -> String) -> Option<Value> {
        let nav = self.navigation.as_ref()?.borrow();
        let mut report = serde_json::json!(nav.metrics);
        report["verified_edges"] = nav.verified.len().into();
        report["modeled_rooms"] = self.rooms.len().into();
        report["modeled_edges"] = self.exits.values().map(Vec::len).sum::<usize>().into();
        report["visited_rooms"] = nav.visited.len().into();
        report["blockers"] = nav
            .blockers
            .iter()
            .map(|(&(actor, target), conditions)| {
                let conditions = conditions.iter().map(atom).collect::<Vec<_>>();
                serde_json::json!({"actor":actor,"target":target,"conditions":conditions})
            })
            .collect();
        Some(report)
    }

    pub(crate) fn observe_step(
        &self,
        step: Option<Step>,
        view: &View,
        safe: bool,
        reads: &Crossings,
    ) {
        let Some(cell) = &self.navigation else { return };
        let mut nav = cell.borrow_mut();
        nav.memo.clear();
        nav.offers.clear();
        nav.missing.clear();
        nav.repairs.clear();
        nav.refused = None;
        nav.continuing = None;
        let Some(Step {
            request,
            edge,
            setup,
            continuation,
            ..
        }) = step
        else {
            return;
        };
        nav.metrics.continuations += usize::from(continuation);
        let Request {
            actor, from, to, ..
        } = request;
        let key = (actor, from, edge);
        let dest = self.exits[&from][edge].to;
        let mem = view.vm.memory();
        let room = self.actor_room(mem, actor);
        if !safe {
            nav.metrics.unsafe_steps += 1;
            nav.verified.remove(&key);
            return;
        }
        let arrived = match &setup {
            Some(Leaf::Parent(item, holder)) => objects::parent(mem, *item) != *holder,
            Some(test) => test.holds(view),
            None => room == Some(dest),
        };
        if !arrived {
            nav.metrics.failed_steps += 1;
            nav.verified.remove(&key);
            if setup.is_none() && room == Some(from) {
                let words = &self.actors[&actor].commands;
                nav.refused = Some(words[self.exits[&from][edge].direction]);
                for (&gate @ (item, bit, set), &open) in &self.gates {
                    let holder = objects::parent(mem, item);
                    if (holder == from || holder == actor)
                        && !holds(mem, gate)
                        && reads.tested(view.vm, gate)
                    {
                        let command = self.actors[&actor].commands[open];
                        nav.repairs.insert(command);
                        nav.metrics.observed_gates += 1;
                        nav.offers.insert(
                            command,
                            Step {
                                request,
                                edge,
                                setup: Some(Leaf::Flag(item, bit, set)),
                                cost: 1,
                                continuation: false,
                            },
                        );
                    }
                }
                if let Some(detour) = self.shortest(
                    mem,
                    request,
                    Some(nav.bounds(to)),
                    Some(key),
                    &mut BTreeSet::new(),
                ) {
                    let command = words[detour.commands[0]];
                    if nav.refused != Some(command) {
                        nav.repairs.insert(command);
                        nav.offers
                            .entry(command)
                            .or_insert_with(|| detour.step(request, false));
                    }
                }
            }
            return;
        }
        if setup.is_some() {
            nav.metrics.gates_resolved += 1;
        } else {
            nav.metrics.verified_steps += 1;
            nav.metrics.vehicle_crossings += usize::from(self.exits[&from][edge].vehicle.is_some());
            nav.verified.insert(key);
            nav.visited.extend([from, dest]);
        }
        if room == Some(to) {
            nav.metrics.arrivals += 1;
        } else if let Some(from) = room {
            nav.continuing = Some(Request { from, ..request });
        }
    }

    pub(crate) fn repairs(
        &self,
        commands: &BTreeSet<usize>,
    ) -> (BTreeSet<usize>, BTreeSet<Leaf>, bool) {
        let Some(cell) = &self.navigation else {
            return Default::default();
        };
        let mut nav = cell.borrow_mut();
        let stalled = commands.is_empty()
            || (commands.len() == 1 && commands.first() == nav.refused.as_ref());
        let missing = if commands.is_empty() {
            std::mem::take(&mut nav.missing)
        } else {
            BTreeSet::new()
        };
        (std::mem::take(&mut nav.repairs), missing, stalled)
    }

    pub(crate) fn offers(
        &self,
        commands: &BTreeSet<usize>,
        repairs: &BTreeSet<usize>,
    ) -> (BTreeMap<usize, Step>, Option<usize>) {
        let Some(cell) = &self.navigation else {
            return Default::default();
        };
        let mut nav = cell.borrow_mut();
        let mut offers = std::mem::take(&mut nav.offers);
        offers.retain(|id, _| commands.contains(id) || repairs.contains(id));
        if !repairs.is_empty() || offers.len() != commands.len() {
            return (offers, None);
        }
        let next = offers
            .iter()
            .find(|(_, s)| Some(s.request) == nav.continuing)
            .map(|(&id, _)| id);
        (offers, next)
    }

    // A missing predicate can itself be regressed through the ordinary command index.
    fn setup(
        &self,
        mem: &[u8],
        req: Request,
        edge: &Edge,
    ) -> Result<Vec<(usize, Leaf)>, Option<Leaf>> {
        let Request {
            actor, from, cargo, ..
        } = req;
        if edge.intercepted == Some(actor) {
            return Err(None);
        }
        let mut steps = vec![];
        if let Some(vehicle) = edge.vehicle
            && objects::parent(mem, vehicle) != from
        {
            return Err(None);
        }
        let holder = objects::parent(mem, actor);
        if let Some((bit, leave)) = self.boarding.get(&holder).and_then(|b| b.leave)
            && objects::parent(mem, holder) == from
            && objects::flag(mem, from, bit)
        {
            steps.push((leave, Leaf::Parent(actor, holder)));
        }
        if let Some(&leave) = self.transport.leave.get(&holder)
            && objects::parent(mem, holder) == from
        {
            steps.push((leave, Leaf::Parent(actor, holder)));
        }
        if let Some(g) = edge.gate.filter(|&g| !holds(mem, g)) {
            let holder = objects::parent(mem, g.0);
            let test = Leaf::Flag(g.0, g.1, g.2);
            if holder != from && self.rooms.contains(&holder) {
                return Err(Some(test));
            }
            steps.push((*self.gates.get(&g).ok_or_else(|| Some(test.clone()))?, test));
        }
        if !edge.checks.is_empty() && !self.actors[&actor].prefix.is_empty() {
            let room = self.transport.room.ok_or(None)?;
            let origin = Leaf::Global(room, goal::Compare::Eq, from as i16);
            if !edge.checks.iter().any(|(t, _)| *t == origin) {
                return Err(None);
            }
        }
        let inventory_gate = self.navigation.is_some()
            && edge.capacity == Some(0)
            && from == goal::global(mem, 0) as u16;
        for (test, setup) in &edge.checks {
            let cmd = match *test {
                Leaf::Global(slot, op, n) => {
                    let v = if slot == 0 || Some(slot) == self.transport.room {
                        from as i16
                    } else {
                        goal::global(mem, slot)
                    };
                    if op.holds(v, n) || inventory_gate && slot != 0 {
                        continue;
                    }
                    *setup
                }
                Leaf::Flag(id, bit, set) => {
                    let g = (id, bit, set);
                    if holds(mem, g) {
                        continue;
                    }
                    self.gates.get(&g).copied()
                }
                Leaf::Parent(child, parent) if objects::parent(mem, child) == parent => continue,
                _ => None,
            };
            steps.push((cmd.ok_or_else(|| Some(test.clone()))?, test.clone()));
        }
        if let Some(max) = edge.capacity.filter(|&n| n > 0 || inventory_gate) {
            let load = (1..=objects::count(mem))
                .filter(|&id| objects::parent(mem, id) == actor)
                .count();
            let excess = load.saturating_sub(max);
            let spare = self
                .release
                .iter()
                .filter(|&(&item, _)| {
                    item != cargo
                        && self.droppable(mem, actor, item)
                        && !edge
                            .checks
                            .iter()
                            .any(|(g, _)| *g == Leaf::Parent(item, actor))
                })
                .map(|(&item, &cmd)| (cmd, Leaf::Parent(item, actor)))
                .take(excess);
            let before = steps.len();
            steps.extend(spare);
            if steps.len() - before != excess {
                return Err(None);
            }
        }
        Ok(steps)
    }

    // Reuse a witnessed walk only if still feasible at the optimistic hop bound.
    fn cached(&self, mem: &[u8], mut req: Request, nav: &Navigator) -> Option<Vec<usize>> {
        let edges = nav.paths.get(&req)?;
        if edges.len() != *nav.bounds.get(&req.to)?.get(&req.from)? {
            return None;
        }
        let mut path = Vec::with_capacity(edges.len());
        for &id in edges {
            if !nav.verified.contains(&(req.actor, req.from, id)) {
                return None;
            }
            let edge = &self.exits[&req.from][id];
            if !self.setup(mem, req, edge).ok()?.is_empty() {
                return None;
            }
            path.push(edge.direction);
            req.from = edge.to;
        }
        Some(path)
    }

    pub(super) fn route(
        &self,
        mem: &[u8],
        actor: u16,
        from: u16,
        to: u16,
        cargo: u16,
    ) -> Option<Vec<usize>> {
        if from == to {
            return Some(vec![]);
        }
        let req = Request {
            actor,
            from,
            to,
            cargo,
        };
        let Some(cell) = &self.navigation else {
            return self
                .shortest(mem, req, None, None, &mut BTreeSet::new())
                .map(|p| p.commands);
        };
        let mut nav = cell.borrow_mut();
        nav.metrics.queries += 1;
        if let Some(hit) = nav.memo.get(&req).cloned() {
            nav.metrics.memo_hits += 1;
            return hit;
        }
        let mut missing = BTreeSet::new();
        let result = if let Some(commands) = self.cached(mem, req, &nav) {
            nav.metrics.cache_hits += 1;
            let id = nav.paths[&req][0];
            Some(Path {
                commands,
                edges: vec![id],
                setup: None,
            })
        } else {
            let bounds = nav.bounds(to);
            self.shortest(mem, req, Some(bounds), None, &mut missing)
                .inspect(|p| {
                    nav.paths.insert(req, p.edges.clone());
                })
        };
        let commands = result.map(|p| {
            let first = self.actors[&actor].commands[p.commands[0]];
            let step = p.step(req, Some(req) == nav.continuing);
            let rank = |s: &Step| (Some(s.request) != nav.continuing, s.cost);
            if nav
                .offers
                .get(&first)
                .is_none_or(|old| rank(&step) < rank(old))
            {
                nav.offers.insert(first, step);
            }
            p.commands
        });
        if commands.is_none() {
            nav.metrics.unreachable += 1;
            nav.blockers
                .entry((actor, to))
                .or_default()
                .extend(missing.iter().cloned());
            nav.missing.extend(missing);
        }
        nav.memo.insert(req, commands.clone());
        commands
    }

    // A zero heuristic preserves the original Dijkstra order for existing policies.
    fn shortest(
        &self,
        mem: &[u8],
        req: Request,
        bounds: Option<&HashMap<u16, usize>>,
        failed: Option<(u16, u16, usize)>,
        missing: &mut BTreeSet<Leaf>,
    ) -> Option<Path> {
        let Request {
            actor, from, to, ..
        } = req;
        let bound = |room| bounds.map_or(Some(0), |d| d.get(&room).copied());
        let mut pending = BinaryHeap::from([Reverse((bound(from)?, 0, from))]);
        let mut dist = HashMap::from([(from, 0)]);
        let mut prev = HashMap::new();
        while let Some(Reverse((_, cost, room))) = pending.pop() {
            if room == to {
                break;
            }
            if dist[&room] != cost {
                continue;
            }
            for (id, edge) in self.exits.get(&room).into_iter().flatten().enumerate() {
                let Some(h) = bound(edge.to) else { continue };
                if failed == Some((actor, room, id)) {
                    continue;
                }
                let steps = match self.setup(mem, Request { from: room, ..req }, edge) {
                    Ok(steps) => steps,
                    Err(reason) => {
                        if bounds.is_some() && h < bound(room)? {
                            missing.extend(reason)
                        }
                        continue;
                    }
                };
                let next = cost + 1 + steps.len();
                if dist.get(&edge.to).is_none_or(|&d| next < d) {
                    dist.insert(edge.to, next);
                    prev.insert(edge.to, (room, id, steps));
                    pending.push(Reverse((next + h, next, edge.to)));
                }
            }
        }
        let mut path = Path::default();
        let mut room = to;
        while room != from {
            let (parent, id, steps) = prev.remove(&room)?;
            path.edges.push(id);
            path.commands.push(self.exits[&parent][id].direction);
            if parent == from {
                path.setup = steps.first().map(|(_, g)| g.clone())
            }
            path.commands
                .extend(steps.into_iter().rev().map(|(cmd, _)| cmd));
            room = parent;
        }
        path.commands.reverse();
        path.edges.reverse();
        Some(path)
    }
}

#[derive(Default)]
struct Path {
    commands: Vec<usize>,
    edges: Vec<usize>,
    setup: Option<Leaf>,
}

impl Path {
    fn step(&self, request: Request, continuation: bool) -> Step {
        Step {
            request,
            continuation,
            edge: self.edges[0],
            setup: self.setup.clone(),
            cost: self.commands.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires fixtures"]
    fn recheck_cached_crossings_after_restore() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let mut vm = goal::boot(&story, 1)?;
        let closed = crate::begin(&mut vm, &["n".into(), "e".into()])?;
        let who = objects::resolve("cretin", &vm)?;
        let behind = objects::resolve("Behind House", &vm)?;
        let kitchen = objects::resolve("Kitchen", &vm)?;
        let window = objects::resolve("kitchen window", &vm)?;
        let mut world = World::default();
        world.actors.insert(who, Actor::default());
        world.edge(
            behind.into(),
            kitchen.into(),
            "west",
            Some((window.into(), 11, true)),
            None,
        );
        let open = world.word("open window".into());
        let mut words = vec![];
        world.compile(&mut |s| {
            words.push(s);
            Ok(words.len() - 1)
        })?;
        world.enable_navigation();
        let route = |w: &World, v: &Vm| w.routes(v.memory(), &Leaf::Parent(who, kitchen), 2);
        assert!(route(&world, &vm).is_empty());
        let (_, missing, _) = world.repairs(&BTreeSet::new());
        assert_eq!(missing, BTreeSet::from([Leaf::Flag(window, 11, true)]));
        world.gates.insert((window, 11, true), open);
        let watch = BTreeSet::new();
        let observe = |vm: &Vm, step, safe| {
            world.observe_step(
                step,
                &View {
                    vm,
                    text: "",
                    visited: &watch,
                    ended: false,
                },
                safe,
                &Crossings::default(),
            )
        };
        let next = |vm: &Vm| {
            let paths = route(&world, vm);
            let first = paths[0][0];
            let (mut offers, _) = world.offers(&BTreeSet::from([first]), &BTreeSet::new());
            (words[first].as_str(), offers.remove(&first).unwrap())
        };
        observe(&vm, None, true);
        let (line, setup) = next(&vm);
        assert_eq!(line, "open window");
        vm.line(line)?;
        vm.run(&watch)?;
        observe(&vm, Some(setup), true);
        let opened = vm.state();
        let (line, cross) = next(&vm);
        assert_eq!(line, "west");
        vm.line(line)?;
        vm.run(&watch)?;
        observe(&vm, Some(cross), true);
        vm.restore(&opened);
        observe(&vm, None, true);
        let (line, cross) = next(&vm);
        assert_eq!(line, "west");
        assert_eq!(
            world.navigation_report(|g| format!("{g:?}")).unwrap()["cache_hits"],
            1
        );
        vm.restore(&closed);
        observe(&vm, None, true);
        assert_eq!(next(&vm).0, "open window");
        assert_eq!(
            world.navigation_report(|g| format!("{g:?}")).unwrap()["cache_hits"],
            1
        );
        observe(&vm, Some(cross), false);
        let report = world.navigation_report(|g| format!("{g:?}")).unwrap();
        assert_eq!(report["unsafe_steps"], 1);
        assert_eq!(report["verified_edges"], 0);
        Ok(())
    }
}

"""Shortest suffixes for guarded room transitions and local operations."""

from collections import defaultdict
from dataclasses import dataclass, replace
from heapq import heappop, heappush
from itertools import count

from tqdm import tqdm

from tools import containment, finite_plan


@dataclass
class Arc:
    """One simultaneous transition in the room graph."""

    source: int
    target: int
    rule: dict
    commands: tuple = ()
    cost: int = 1


class Arrivals:
    """Verified command prefixes indexed by room, matched on live fields only."""

    def __init__(self, initial):
        self.initial = initial
        self.rooms = defaultdict(dict)

    def remember(self, room, commands, changes):
        """Keep each concrete history distinct even if it shares a location."""
        key = tuple(commands)
        if key not in self.rooms[room]:
            self.rooms[room][key] = Arc(
                0, room, {"effects": changes.copy(), "checkpoint": room}, key, len(key)
            )

    def match(self, room, needs):
        """Every pending requirement must hold in the same arrival."""
        return min(
            (
                arc
                for arc in self.rooms.get(room, {}).values()
                if all(
                    arc.rule["effects"].get(k, self.initial[k]) in vs for k, vs in needs
                )
            ),
            key=lambda arc: arc.cost,
            default=None,
        )


def domains(initial, arcs):
    """Bound assignment fields by their producers without relaxing arithmetic."""
    values = defaultdict(set)
    words = set()
    for arc in arcs:
        for key, value in arc.rule.get("effects", {}).items():
            values[key].add(value)
        words.update(arc.rule.get("deltas", {}))
    return {
        k: (
            finite_plan.word_domain()
            if k in words
            else frozenset({v} | values.get(k, set()))
        )
        for k, v in initial.items()
    }


def subset(left, right):
    """Every entry satisfying left also satisfies right."""
    constraints = dict(left)
    return all(
        k in constraints and v.intersection(constraints[k]) == constraints[k]
        for k, v in right
    )


def possible_parents(initial, arcs):
    """Bound ancestry by relaxed reachability before expanding tree tests."""
    rows = []
    for arc in arcs:
        guards = [
            t
            for t in arc.rule.get("guards", ())
            if not t[0].startswith(("child:", "access:", "within:"))
        ]
        rows.append(dict(arc.rule, guards=guards))
    values, _ = finite_plan.closure(initial, rows)
    return values


class Table:
    """Each location maps a conjunction of required fields to a cost-to-go."""

    estimate = None

    def __init__(self, arcs, initial, rooms=(), boundaries=None):
        self.initial = initial
        self.domains = domains(initial, arcs)
        self.projection = containment.Projection(
            possible_parents(initial, arcs), rooms, boundaries
        )
        self.arcs = [
            replace(a, rule=dict(a.rule, guards=guards))
            for a in arcs
            for guards in self.projection.lower(
                a.rule.get("guards", ()), a.rule.get("effects")
            )
        ]
        self.rules = [finite_plan.Relation(a.rule) for a in self.arcs]
        self.incoming = defaultdict(list)
        self.writers = defaultdict(list)
        for i, (arc, rule) in enumerate(zip(self.arcs, self.rules)):
            if arc.cost < 0:
                raise ValueError("nonnegative transition cost required")
            if not rule.accepts():
                continue
            if arc.source != arc.target:
                self.incoming[arc.target].append(i)
            else:
                for key in rule.effects.keys() | rule.deltas.keys():
                    self.writers[arc.source, key].append(i)

    def predecessors(self, room, needs):
        """Only revisit local producers that can change a live requirement."""
        candidates = set(self.incoming[room])
        for key, _ in needs:
            candidates.update(self.writers[room, key])
        for i in sorted(candidates):
            prior = self.rules[i].preimage(needs, self.domains)
            if prior is not None:
                yield i, prior

    def solve(self, start, target, tests, limit, arrivals=None):
        """Regress from a room and arbitrary simultaneous membership tests."""
        goals = {}
        for guards in self.projection.lower(tests):
            goal = finite_plan.Relation({"guards": guards}).preimage((), self.domains)
            if goal is not None:
                goals[goal] = guards
        if not goals:
            return {"status": "outside domains", "expanded": 0}
        rooms = (
            [target]
            if target is not None
            else sorted({start} | {a.target for a in self.arcs})
        )
        return Search(self, rooms, goals).run(start, limit, arrivals)


class Labels:
    """Index suffix requirements by sorted field names and allowed values."""

    def __init__(self):
        self.cost = float("inf")
        self.children = {}

    def dominates(self, needs, cost, start=0):
        """A cheaper label dominates if each constrained field admits the new set."""
        if self.cost <= cost:
            return True
        for i in range(start, len(needs)):
            key, values = needs[i]
            if key in self.children:
                for allowed, child in self.children[key].items():
                    if allowed.intersection(values) == values and child.dominates(
                        needs, cost, i + 1
                    ):
                        return True
        return False

    def settle(self, needs, cost):
        """Insert only undominated labels, allowing cheaper replacements."""
        ordered = sorted(needs)
        if self.dominates(ordered, cost):
            return False
        node = self
        for key, values in ordered:
            branches = node.children.setdefault(key, {})
            if values not in branches:
                branches[values] = Labels()
            node = branches[values]
        node.cost = cost
        return True


class Search:
    """Settle suffix labels in increasing cost order with dominance pruning."""

    def __init__(self, table, rooms, goals):
        self.table = table
        self.goals = goals
        self.best = {(room, goal): 0 for room in rooms for goal in goals}
        self.queue = []
        self.serial = count()
        for node in self.best:
            self.enqueue(node, 0)
        self.successor = {}
        self.settled = defaultdict(Labels)

    def enqueue(self, node, cost):
        """Use the remaining prefix bound only for boot-rooted searches."""
        prior = self.table.estimate(*node) if self.table.estimate else 0
        if prior != float("inf"):
            heappush(self.queue, (cost + prior, prior, next(self.serial), cost, *node))

    def relax(self, node, cost):
        """Replace a backpointer only on strict cost improvement."""
        for i, prior in self.table.predecessors(*node):
            arc = self.table.arcs[i]
            candidate = cost + arc.cost
            key = (arc.source, prior)
            if key not in self.best or candidate < self.best[key]:
                self.best[key] = candidate
                self.successor[key] = i, node
                self.enqueue(key, candidate)

    def run(self, start, limit, arrivals):
        """Find a settled entry satisfied by the complete boot state."""
        with tqdm(desc="interfaces", unit="state") as progress:
            while self.queue and progress.n < limit:
                _, _, _, cost, room, needs = heappop(self.queue)
                node = (room, needs)
                if cost != self.best[node] or not self.settled[room].settle(
                    needs, cost
                ):
                    continue
                progress.update()
                prefix = arrivals.match(room, needs) if arrivals else None
                if prefix or (
                    room == start
                    and all(self.table.initial[k] in vs for k, vs in needs)
                ):
                    path = []
                    while node in self.successor:
                        i, node = self.successor[node]
                        path.append(i)
                    return {
                        "status": "witness",
                        "path": path,
                        "bindings": self.goals[node[1]],
                        "cost": cost + (prefix.cost if prefix else 0),
                        "prefix": prefix,
                        "expanded": progress.n,
                        "rooms": len(self.settled),
                    }
                self.relax(node, cost)
            return {
                "status": "bounded" if self.queue else "exhausted",
                "expanded": progress.n,
                "rooms": len(self.settled),
            }

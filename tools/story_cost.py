"""Bound the minimum prefix needed to support a regression interface."""

from collections import defaultdict, deque
from copy import copy
from math import inf
from heapq import heappop, heappush

import networkx as nx

from tools import finite_plan


def read_index(edges):
    """Index finite action prerequisites by fact."""
    readers = defaultdict(list)
    for i, (source, _, _, tests, _) in enumerate(edges):
        readers["@room", source].append(i)
        for key, values in tests:
            for value in values:
                readers[key, value].append(i)
    return readers


def relaxed_costs(edges, initial, start):
    """Earliest action costs under delete relaxation with conjunctive guards."""
    costs = defaultdict(dict)
    readers = read_index(edges)
    queue = []
    for key, value in (initial | {"@room": start}).items():
        if (key, value) in readers:
            heappush(queue, (0, key, value))
    done = {}
    while queue:
        cost, key, value = heappop(queue)
        if value in costs[key]:
            continue
        costs[key][value] = cost
        for i in readers[key, value]:
            edge = edges[i]
            if i in done or edge[0] not in costs["@room"]:
                continue
            if all(not costs[k].keys().isdisjoint(vs) for k, vs in edge[3]):
                done[i] = cost + edge[2]
                heappush(queue, (done[i], "@room", edge[1]))
                for k, v in edge[4].items():
                    heappush(queue, (done[i], k, v))
    return done


def compile_edges(table, enabled, values):
    """Keep finite guards and project arithmetic fields out of the relaxation."""
    for i in enabled:
        arc, rule = table.arcs[i], table.rules[i]
        tests = [
            (k, finite_plan.intersect(values[k], test))
            for k, test in rule.guards.items()
            if isinstance(table.domains[k], frozenset)
        ]
        writes = {
            k: v
            for k, v in rule.effects.items()
            if isinstance(table.domains[k], frozenset)
        }
        yield arc.source, arc.target, arc.cost, tests, writes


class Support:
    """Bound travel through the cheapest enabled producer of each required value."""

    def __init__(self, table, enabled, values):
        graph = nx.DiGraph()
        self.edges = list(compile_edges(table, enabled, values))
        for src, dst, length, _, _ in self.edges:
            if not graph.has_edge(src, dst) or graph[src][dst]["cost"] > length:
                graph.add_edge(src, dst, cost=length)
        self.paths = dict(nx.all_pairs_dijkstra_path_length(graph, weight="cost"))
        for key, domain in table.domains.items():
            if isinstance(domain, frozenset):
                table.domains[key] = domain.intersection(values[key])
        self.reset(table.initial, 0)

    def reset(self, state, room):
        """Recompute reachable producer costs from the active prompt."""
        self.initial = state
        self.start = self.paths.get(room, {room: 0})
        self.writers = defaultdict(set)
        self.cache = {}
        for i, cost in relaxed_costs(self.edges, state, room).items():
            _, dst, _, _, writes = self.edges[i]
            for key, value in writes.items():
                self.writers[key].add((cost, dst, value))

    def resume(self, table, state, room):
        """Start a suffix at a verified prompt without reusing boot events."""
        result = copy(table)
        result.initial = state
        result.estimate = copy(self)
        result.estimate.reset(state, room)
        result.domains = {
            k: vs | {state[k]} if isinstance(vs, frozenset) else vs
            for k, vs in table.domains.items()
        }
        return result

    def __call__(self, room, needs):
        bound = self.start.get(room, inf)
        for key, allowed in needs:
            if not isinstance(allowed, frozenset) or self.initial[key] in allowed:
                continue
            request = (room, key, allowed)
            if request not in self.cache:
                self.cache[request] = min(
                    (
                        cost + self.paths[dest].get(room, inf)
                        for cost, dest, value in self.writers[key]
                        if value in allowed
                    ),
                    default=inf,
                )
            bound = max(bound, self.cache[request])
        return bound


def masks_for(table, values):
    """Propagate finite field domains along room edges, joining alternative arrivals."""

    bits = {}
    masks = defaultdict(int)
    initial = 0
    for key, domain in table.domains.items():
        if not isinstance(domain, frozenset) or len(values[key]) < 2:
            continue
        for value in sorted(values[key]):
            bit = 1 << len(bits)
            bits[key, value] = bit
            masks[key] |= bit
        initial |= bits[key, table.initial[key]]
    return bits, masks, initial


def local_edges(table, enabled, values, bits, masks):
    """Compile simultaneous guard restriction and assignment into bit masks."""
    edges = defaultdict(list)
    for i in enabled:
        rule = table.rules[i]
        tests = []
        clear = writes = 0
        for key, test in rule.guards.items():
            if key in masks:
                allowed = sum(
                    bits[key, v] for v in finite_plan.intersect(values[key], test)
                )
                tests.append(allowed)
                clear |= masks[key] ^ allowed
        for key, value in rule.effects.items():
            if key in masks:
                clear |= masks[key]
                writes |= bits[key, value]
        edges[table.arcs[i].source].append(
            (i, table.arcs[i].target, tests, ~clear, writes)
        )
    return edges


def localize(table, enabled, values):
    """Join alternative arrivals while retaining location-dependent constraints."""
    bits, masks, initial = masks_for(table, values)
    edges = local_edges(table, enabled, values, bits, masks)
    return propagate(edges, initial)


def propagate(edges, initial):
    """Compute a least fixed point over guarded edges."""
    states = {0: initial}
    queue = deque([0])
    pending = {0}
    active = set()
    while queue:
        room = queue.popleft()
        pending.remove(room)
        state = states[room]
        for i, target, tests, keep, writes in edges[room]:
            if all(state & test for test in tests):
                active.add(i)
                merged = states.get(target, 0) | (state & keep) | writes
                if states.get(target) != merged:
                    states[target] = merged
                    if target not in pending:
                        pending.add(target)
                        queue.append(target)
    return active


def custody(table, enabled, values, player, target):
    """Find mandatory acquisitions by removing each custody effect in turn."""
    bits, masks, initial = masks_for(table, values)
    edges = local_edges(table, enabled, values, bits, masks)
    arrivals = {i for i in enabled if table.arcs[i].target == target}
    if not arrivals:
        return []
    required = {}
    for (key, value), bit in bits.items():
        if value != player or not key.startswith("parent:") or initial & bit:
            continue
        active = propagate(
            {
                room: [row for row in rows if not row[-1] & bit]
                for room, rows in edges.items()
            },
            initial,
        )
        if not arrivals.intersection(active):
            required[key] = {
                k
                for i in active
                for k, v in table.rules[i].effects.items()
                if v == player
            }
    return [
        (key, [player], True)
        for key, reachable in required.items()
        if required.keys() - {key} <= reachable
    ]

"""Recover order from location guards in the native regression model."""

from collections import defaultdict

import networkx as nx

from tools.panel import changes, replay_trace
from tools.world import inventory


def boot(solver, story, seed):
    """Include dynamic writes made before the first command."""
    data = story.read_bytes()
    state = {
        int(key.split(":")[1]): f["initial"]
        for key, f in inventory(data).items()
        if key.startswith("parent:")
    }
    for e in changes(replay_trace(solver, story, seed, [])[0]):
        if e["field"] == 4:
            state[e["object"]] = e["after"]
    return state


def infer(rules, initial):
    """Only explicit actor location guards consume modeled travel effects."""
    producers = defaultdict(set)
    consumers = defaultdict(set)
    for rule in rules:
        i = rule["id"]
        for obj, room in rule["locations"]:
            consumers[obj, room].add(i)
        if rule["arrival"]:
            producers[tuple(rule["arrival"])].add(i)
        for e in rule["changes"]:
            if e["field"] == 4:
                producers[e["object"], e["after"]].add(i)
    reasons = defaultdict(list)
    for fact, users in consumers.items():
        obj, room = fact
        if initial[obj] == room:
            continue
        writers = producers[fact]
        for user in users:
            if len(writers) - (user in writers) == 1:
                reasons[(writers - {user}).pop(), user].append(fact)
    return reasons


def graph(rules):
    """Index the explicit partial order."""
    result = nx.DiGraph()
    for rule in rules:
        result.add_node(rule["id"])
        result.add_edges_from((p, rule["id"]) for p in rule["requires"])
    return result


class _Reachability:
    """Encode each strict descendant set as bits in reverse topological order."""

    def __init__(self, order):
        self.nodes = list(nx.topological_sort(order))
        self.nodes.reverse()
        self.bit = {node: 1 << i for i, node in enumerate(self.nodes)}
        self.rows = dict.fromkeys(order, 0)
        for node in self.nodes:
            row = 0
            for child in order[node]:
                row |= self.bit[child] | self.rows[child]
            self.rows[node] = row

    def covers(self):
        """The highest remaining bit is minimal among remaining descendants."""
        for node, row in self.rows.items():
            # Keep NetworkX reduction iteration order for the intervention probes.
            children = set()
            while row:
                child = self.nodes[row.bit_length() - 1]
                children.add(child)
                row &= ~(self.bit[child] | self.rows[child])
            for child in children:
                yield node, child

    def project(self, model, skip=()):
        """Emit cover prerequisites directly, preserving operator inventory."""
        parents = defaultdict(list)
        for edge in self.covers():
            if edge not in skip:
                left, right = edge
                parents[right].append(left)
        return {
            **model,
            "rules": [
                dict(r, requires=sorted(parents[r["id"]])) for r in model["rules"]
            ],
        }


def ordered_pairs(order):
    """Count distinct precedence relations, including indirect ones."""
    return sum(row.bit_count() for row in _Reachability(order).rows.values())


def ablate(model, initial):
    """Remove precedence implied by guard producers or by other retained edges."""
    order = _Reachability(graph(model["rules"]))
    reasons = infer(model["rules"], initial)
    if any(not order.rows[left] & order.bit[right] for left, right in reasons):
        raise ValueError("location assumptions change the partial order")
    return order.project(model, reasons), reasons


def recover(model, initial):
    """Reconstruct the reduced graph using only retained rules and initial parents."""
    reasons = infer(model["rules"], initial)
    order = graph(model["rules"])
    order.add_edges_from(reasons)
    return _Reachability(order).project(model)


def positions(rules, commands):
    """Match unique actions, including prerequisites of later mandatory actions."""
    order = graph(rules)
    names = {r["id"]: r["cmd"] for r in rules}
    ids = defaultdict(set)
    for i, name in names.items():
        ids[name].add(i)
    needed = {next(iter(ids[c])) for c in commands if len(ids[c]) == 1}
    for i in reversed(list(nx.topological_sort(order))):
        if i in needed:
            needed.update(order.pred[i])
    blocked = dict(order.in_degree())
    ready = defaultdict(set)
    for i, name in names.items():
        if not blocked[i]:
            ready[name].add(i)
    placed = {}
    for turn, cmd in enumerate(commands):
        choices = ready[cmd]
        if len(choices) > 1:
            choices = choices & needed
        if len(choices) == 1:
            i = next(iter(choices))
            ready[cmd].remove(i)
            placed[i] = turn
            for child in order[i]:
                blocked[child] -= 1
                if not blocked[child]:
                    ready[names[child]].add(child)
    return placed


def reversals(rules, commands, turns=None):
    """Reverse one cover pair while respecting all other precedence relations."""
    order = graph(rules)
    if turns is None:
        turns = positions(rules, commands)
    by_id = {r["id"]: r for r in rules}
    for left, right in _Reachability(order).covers():
        if (
            left not in turns
            or right not in turns
            or not local_pair(by_id[left], by_id[right])
        ):
            continue
        start, end = turns[left], turns[right]
        if not any(start < turns[i] < end for i in order[left] if i in turns):
            yield start, end, left, right
        elif not any(start < turns[i] < end for i in order.pred[right] if i in turns):
            yield end, start, left, right


def local_pair(left, right):
    """Select different stationary commands with disjoint observed object writes."""
    place = left["locations"]
    if not place or place != right["locations"] or left["cmd"] == right["cmd"]:
        return False
    actors = {a for a, _ in place}
    writes = set()
    for rule in (left, right):
        if rule["arrival"]:
            return False
        objects = {e["object"] for e in rule["changes"]}
        if objects & (actors | writes):
            return False
        writes.update(objects)
    return True


def relax(model, pairs):
    """Delete only the specified cover pairs, preserving all other reachability."""
    order = _Reachability(graph(model["rules"]))
    removed = set(pairs)
    if removed and removed.difference(order.covers()):
        raise ValueError("expected cover edges")
    # Removing only covers preserves transitivity, even for adjacent deletions.
    for left, right in removed:
        order.rows[left] &= ~order.bit[right]
    return order.project(model)

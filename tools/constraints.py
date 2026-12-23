"""Recover order from location guards in the native regression model."""

from collections import defaultdict
import json
import subprocess
from tempfile import NamedTemporaryFile

import networkx as nx

from tools.panel import changes
from tools.world import inventory


def boot(solver, story, seed):
    """Include dynamic writes made before the first command."""
    data = story.read_bytes()
    state = {
        int(key.split(":")[1]): f["initial"]
        for key, f in inventory(data).items()
        if key.startswith("parent:")
    }
    with NamedTemporaryFile(dir=story.parent) as source:
        ir = json.loads(
            subprocess.check_output(
                [solver, story, "--ir", f"--trace={source.name}", f"--seed={seed}"]
            )
        )
    for e in changes(ir["trace"]["turns"][0]):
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
        for user in users:
            writers = producers[fact] - {user}
            if len(writers) == 1:
                reasons[writers.pop(), user].append(fact)
    return reasons


def graph(rules):
    """Index the explicit partial order."""
    result = nx.DiGraph()
    for rule in rules:
        result.add_node(rule["id"])
        result.add_edges_from((p, rule["id"]) for p in rule["requires"])
    return result


def project(model, order):
    """Replace prerequisites without changing the operator inventory."""
    return {
        **model,
        "rules": [
            dict(r, requires=sorted(order.predecessors(r["id"])))
            for r in model["rules"]
        ],
    }


def ablate(model, initial):
    """Remove precedence implied by guard producers or by other retained edges."""
    original = graph(model["rules"])
    reasons = infer(model["rules"], initial)
    joint = original.copy()
    joint.add_edges_from(reasons)
    reduced = nx.transitive_reduction(joint)
    if (
        nx.transitive_closure_dag(joint).edges
        != nx.transitive_closure_dag(original).edges
    ):
        raise ValueError("location assumptions change the partial order")
    retained = reduced.copy()
    retained.remove_edges_from(reasons)
    return project(model, retained), reasons


def recover(model, initial):
    """Reconstruct the reduced graph using only retained rules and initial parents."""
    reasons = infer(model["rules"], initial)
    order = graph(model["rules"])
    order.add_edges_from(reasons)
    return project(model, nx.transitive_reduction(order))


def positions(rules, commands):
    """Match unique actions, including prerequisites of later mandatory actions."""
    order = graph(rules)
    ids = defaultdict(set)
    for r in rules:
        ids[r["cmd"]].add(r["id"])
    needed = {next(iter(ids[c])) for c in commands if len(ids[c]) == 1}
    for i in needed.copy():
        needed.update(nx.ancestors(order, i))
    placed = {}
    for turn, cmd in enumerate(commands):
        ready = {
            i
            for i in ids[cmd]
            if i not in placed and order.pred[i].keys() <= placed.keys()
        }
        if len(ready) > 1:
            ready &= needed
        if len(ready) == 1:
            placed[ready.pop()] = turn
    return placed


def reversals(rules, commands):
    """Reverse one cover pair while respecting all other precedence relations."""
    order = graph(rules)
    turns = positions(rules, commands)
    by_id = {r["id"]: r for r in rules}
    for left, right in nx.transitive_reduction(order).edges:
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
    order = graph(model["rules"])
    if not set(pairs) <= nx.transitive_reduction(order).edges:
        raise ValueError("expected cover edges")
    closure = nx.transitive_closure_dag(order)
    closure.remove_edges_from(pairs)
    return project(model, nx.transitive_reduction(closure))

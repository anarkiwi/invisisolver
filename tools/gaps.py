"""Recover one static move from retained actor guards and parent writes."""

from collections import defaultdict

from tools import constraints, panel


def _events(rules):
    """Group each actor's entry guards and final parent writes by rule."""
    actors = {obj for rule in rules for obj, _ in rule["locations"]}
    events = defaultdict(dict)
    for rule in rules:
        reads = dict(rule["locations"])
        writes = {e["object"]: e["after"] for e in rule["changes"] if e["field"] == 4}
        if rule["arrival"]:
            actor, dest = rule["arrival"]
            writes[actor] = dest
        for actor in actors.intersection(reads.keys() | writes.keys()):
            events[actor][rule["id"]] = reads.get(actor), writes.get(actor)
    return events


def _segments(events, initial, past):
    """A parent write must be ordered against every read or write of that actor."""
    room = initial
    writer = None
    guards = {}
    for node in past.nodes:
        if node not in events:
            continue
        guard, dest = events[node]
        if writer is not None and not past.rows[node] & past.bit[writer]:
            raise ValueError("unordered writer")
        if dest is not None and any(not past.rows[node] & past.bit[i] for i in guards):
            raise ValueError("unordered guard")
        if guard is not None:
            guards[node] = guard
        if dest is not None:
            yield room, writer, guards
            room, writer, guards = dest, node, {}
    yield room, writer, guards


def _gaps(rules, initial, order):
    past = constraints.Reachability(order.reverse(copy=False))
    for actor, events in _events(rules).items():
        for src, writer, guards in _segments(events, initial[actor], past):
            targets = set(guards.values()) - {src}
            if not targets:
                continue
            if len(targets) != 1:
                raise ValueError("conflicting destinations")
            before = {i for i in guards if guards[i] == src}
            after = guards.keys() - before
            if writer is not None:
                before.add(writer)
            needed = sum(past.bit[i] for i in before)
            if any(past.rows[i] & needed != needed for i in after):
                raise ValueError("unordered source and destination")
            yield actor, src, targets.pop(), before, after


def recover(model, initial, graph):
    """Insert one grounded exit at a unique gap, or return the original model."""
    rules = model["rules"]
    order = constraints.graph(rules)
    try:
        gaps = list(_gaps(rules, initial, order))
    except ValueError:
        return model, "ambiguous"
    if not gaps:
        return model, "no_gap"
    if len(gaps) != 1:
        return model, "ambiguous"
    actor, src, dest, before, after = gaps[0]
    if not graph.has_edge(src, dest) or all(
        "," in r["cmd"] for r in rules if actor in dict(r["locations"])
    ):
        return model, "no_exit"
    step = {"start": src, "end": dest, "duration": 1}
    (move,) = panel.expand([step], actor, graph)
    index = len(rules)
    order.add_edges_from((p, index) for p in before)
    order.add_edges_from((index, q) for q in after)
    result = {**model, "rules": [*rules, dict(move, id=index)]}
    return constraints.Reachability(order).project(result), "inserted"

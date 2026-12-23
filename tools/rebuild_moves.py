"""Reconnect actor travel fragments using retained guards and binary exits."""

from collections import Counter, defaultdict

import networkx as nx

from tools import constraints, panel, turns


def _exits(schema, actor):
    """Group direct and possible callback destinations by direction command."""
    links = defaultdict(set)
    for row in schema["exits"].values():
        if not row.get("to") or "door" in row or "condition" in row:
            continue
        targets = {row["to"]}
        targets.update(
            r["to"]
            for r in row.get("redirects", ())
            if r["object"].get("word", actor) == actor
        )
        for dest in targets:
            links[row["object"], dest].add(row["directions"][0])
    return links


def _ends(order, rules, actor, initial):
    """Cancel each retained departure against the available room arrivals."""
    start = {
        r["id"]: room for r in rules for obj, room in r["locations"] if obj == actor
    }
    end = start.copy()
    for r in rules:
        for e in r["changes"]:
            if e["object"] == actor and e["field"] == 4:
                end[r["id"]] = e["after"]
        if r["arrival"] and r["arrival"][0] == actor:
            end[r["id"]] = r["arrival"][1]
    return _boundaries(order.subgraph(start), start, end, initial)


def _boundaries(graph, start, end, initial):
    balance = Counter([initial, *end.values()])
    balance.subtract(start.values())
    entries = {initial} | {v for i, v in end.items() if start.get(i) != v}
    starts, ends = defaultdict(list), defaultdict(list)
    for node, room in start.items():
        if not graph.pred[node]:
            starts[room].append(node)
        if not graph.succ[node]:
            ends[end[node]].append(node)
    if not starts[initial]:
        ends[initial].append(None)
    needs = {}
    for room in sorted(set(start.values())):
        count = max(-balance[room], int(room not in entries))
        if count:
            if len(starts[room]) != count:
                raise ValueError("ambiguous arrivals")
            needs.update(dict.fromkeys(starts[room], room))
    origins = {
        i: room
        for room, nodes in ends.items()
        if balance[room] == len(nodes)
        for i in nodes
    }
    return needs, origins


def _joins(needs, origins, links, order):
    """Only accept a complete matching whose every edge is indispensable."""
    graph = nx.Graph()
    graph.add_nodes_from(needs)
    for target, dest in needs.items():
        for start, src in origins.items():
            if (src, dest) in links and (
                start is None or not nx.has_path(order, target, start)
            ):
                graph.add_edge(target, ("exit", start))
    matches = nx.bipartite.maximum_matching(graph, top_nodes=needs)
    if len(matches) != 2 * len(needs):
        raise ValueError("no complete exit matching")
    # A free origin or an alternating cycle admits another complete matching.
    exchanges = nx.DiGraph()
    for target in needs:
        for origin in graph[target]:
            if origin not in matches:
                raise ValueError("ambiguous origin")
            if matches[origin] != target:
                exchanges.add_edge(target, matches[origin])
    if not nx.is_directed_acyclic_graph(exchanges):
        raise ValueError("ambiguous exit matching")
    for target, dest in needs.items():
        start = matches[target][1]
        src = origins[start]
        if len(links[src, dest]) != 1:
            raise ValueError("ambiguous direction")
        (cmd,) = links[src, dest]
        yield start, target, src, dest, cmd


def _insert(order, rules, actor, joins):
    candidate = order.copy()
    moves = []
    for start, target, src, dest, cmd in joins:
        index = len(rules) + len(moves)
        if start is not None:
            candidate.add_edge(start, index)
        candidate.add_edge(index, target)
        effect = turns.field_value((actor, "parent", dest))
        move = panel.action(cmd, [[actor, src]], [dict(effect, before=src)])
        moves.append(dict(move, id=index))
    if not nx.is_directed_acyclic_graph(candidate):
        raise ValueError("cyclic joins")
    rules.extend(moves)
    return candidate


def recover(model, initial, compiled):
    """Reconnect forced one-step exits and report unresolved fragment boundaries."""
    rules = list(model["rules"])
    order = constraints.graph(rules)
    report = {"inserted": 0, "moves": [], "unresolved": []}
    actors = {a for r in rules for a, _ in r["locations"]}
    for actor in sorted(actors):
        try:
            if all("," in r["cmd"] for r in rules if actor in dict(r["locations"])):
                raise ValueError("addressed movement")
            needs, origins = _ends(order, rules, actor, initial[actor])
            joins = list(_joins(needs, origins, _exits(compiled[1], actor), order))
            order = _insert(order, rules, actor, joins)
        except ValueError as error:
            report["unresolved"].append({"actor": actor, "reason": str(error)})
            continue
        report["moves"].extend(
            {"actor": actor, "from": src, "to": dest, "cmd": cmd}
            for _, _, src, dest, cmd in joins
        )
    report["inserted"] = len(report["moves"])
    if not report["inserted"]:
        return model, report
    return constraints.Reachability(order).project(dict(model, rules=rules)), report

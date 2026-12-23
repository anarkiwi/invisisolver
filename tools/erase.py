"""Erase rules and score reconstructed commands, effects and direct dependencies."""

from collections import Counter, defaultdict
from copy import deepcopy

import networkx as nx

from tools.action_audit import facts


def _split(model, ids):
    hidden = set(ids)
    kept, removed = [], []
    for rule in model["rules"]:
        (removed if rule["id"] in hidden else kept).append(rule)
    if {r["id"] for r in removed} != hidden:
        raise ValueError("unknown withheld rule")
    return kept, removed


def remove(model, ids):
    """Return only native model fields and the induced graph of survivors."""
    kept, _ = _split(model, ids)
    dense = {r["id"]: i for i, r in enumerate(kept)}
    fields = ("cmd", "locations", "changes", "goal", "duration", "arrival", "outcomes")
    result = {k: model[k] for k in ("story", "seed", "goal")}
    result["rules"] = [
        dict(
            {k: r[k] for k in fields if k in r},
            id=i,
            requires=[dense[p] for p in r["requires"] if p in dense],
        )
        for i, r in enumerate(kept)
    ]
    return deepcopy(result)


def _location(rule):
    return tuple(sorted(map(tuple, rule["locations"])))


def _exact(rule):
    return tuple(
        sorted(
            tuple(c[k] for k in ("object", "field", "mask", "before", "after"))
            for c in rule["changes"]
        )
    )


def _matches(removed, added):
    """Build the compatibility graph with complemented IDs for withheld nodes."""
    locations = defaultdict(list)
    for rule in removed:
        locations[_location(rule)].append(
            (rule, _exact(rule), set(facts(rule["changes"])))
        )
    graph = nx.Graph()
    for rule in added:
        changes = _exact(rule)
        predicted = set(facts(rule["changes"]))
        options = [set(facts([opt])) for opt in rule.get("outcomes", ())]
        for old, expected, writes in locations[_location(rule)]:
            strict = (bool(changes) and changes == expected) or any(
                opt and opt <= writes for opt in options
            )
            if strict or (predicted and predicted <= writes):
                graph.add_edge(
                    rule["id"], ~old["id"], same=strict and rule["cmd"] == old["cmd"]
                )
    return graph


def _alignment(graph):
    """Credit endpoint identities shared by every maximum matching."""
    left = {i for i in graph if i >= 0}
    pairs = nx.bipartite.maximum_matching(graph, top_nodes=left)
    paths = nx.DiGraph()
    paths.add_nodes_from(("start", "end"))
    for node in graph:
        if node not in pairs:
            paths.add_edge(*(("start", node) if node >= 0 else (node, "end")))
    for i in left:
        for j in graph[i]:
            paths.add_edge(*((j, i) if pairs.get(i) == j else (i, j)))
    # Alternating cycles and equal-length exchanges from a free vertex.
    flexible = nx.descendants(paths, "start") | nx.ancestors(paths, "end")
    for component in nx.strongly_connected_components(paths):
        if len(component) > 1:
            flexible.update(component)
    return len(pairs) // 2, {i: ~pairs[i] for i in left - flexible if i in pairs}


def _incident(rules, nodes):
    return {
        (p, r["id"])
        for r in rules
        for p in r["requires"]
        if p in nodes or r["id"] in nodes
    }


def measure(full, ids, candidate):
    """Score appended operators with injective effect and command matching."""
    kept, removed = _split(full, ids)
    rules = candidate["rules"]
    if any(i != r["id"] for i, r in enumerate(rules)) or [
        r["cmd"] for r in rules[: len(kept)]
    ] != [r["cmd"] for r in kept]:
        raise ValueError("expected dense survivors followed by generated rules")
    added = rules[len(kept) :]
    effect_only, effects, forced = _score(removed, added)
    mapping = {i: r["id"] for i, r in enumerate(kept)} | forced
    incident = _incident(full["rules"], {r["id"] for r in removed})
    proposed = _incident(rules, {r["id"] for r in added})
    mapped = {
        (mapping[p], mapping[q]) for p, q in proposed if p in mapping and q in mapping
    }
    commands = Counter(r["cmd"] for r in removed) & Counter(r["cmd"] for r in added)
    return {
        "withheld": len(removed),
        "generated": len(added),
        "commands": commands.total(),
        "effects": effects,
        "effect_only": effect_only,
        "ambiguous": effects - len(forced),
        "incident": len(incident),
        "proposed_edges": len(proposed),
        "recovered_edges": len(mapped & incident),
    }


def _score(removed, added):
    graph = _matches(removed, added)
    effect_only = (
        len(
            nx.bipartite.maximum_matching(graph, top_nodes={i for i in graph if i >= 0})
        )
        // 2
    )
    same = graph.edge_subgraph(
        [(u, v) for u, v, data in graph.edges(data=True) if data["same"]]
    )
    effects, forced = _alignment(same)
    return effect_only, effects, forced

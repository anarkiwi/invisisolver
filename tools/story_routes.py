"""Compile story exits into player moves and route through live door states."""

from collections import defaultdict

import networkx as nx


def network(graph, *, preferred=(), banned=(), resolve=None, prefer_last=False):
    """Bind one movement command per room pair, retaining its door identity."""
    candidates = []
    targets = defaultdict(set)
    for edge in graph["edges"]:
        if not (words := edge.get("directions")):
            continue
        src, dst = edge["object"], edge["to"]
        cmd = next((word for word in words if word in preferred), words[0])
        if (src, cmd, dst) in banned:
            continue
        candidates.append((src, cmd, dst, edge.get("door")))
        if resolve:
            targets[src, cmd].add(dst)
    net = nx.DiGraph()
    for src, cmd, dst, door in candidates:
        if resolve and len(targets[src, cmd]) > 1 and dst != resolve(targets[src, cmd]):
            continue
        if prefer_last or not net.has_edge(src, dst):
            net.add_edge(src, dst, cmd=cmd, door=door)
    return net


def itinerary(net, source, dest, closed=None):
    """Minimize inputs and report which doors require an opening command."""

    def obstacle(edge):
        door = edge.get("door")
        return door if door and closed and closed(door) else None

    def cost(_src, _dst, edge):
        return 1 + (obstacle(edge) is not None)

    path = nx.shortest_path(net, source, dest, weight=cost if closed else None)
    for src, dst in nx.utils.pairwise(path):
        edge = net[src][dst]
        yield edge["cmd"], dst, obstacle(edge)

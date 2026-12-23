"""Regenerate timed travel legs from room exits and endpoint constraints."""

import networkx as nx

from tools.model import exits


def topology(fields, directions):
    """Collect the statically addressed exits of each room."""
    graph = nx.DiGraph()
    for row in exits(fields, directions):
        if "to" in row:
            graph.add_edge(row["object"], row["to"], cmd=row["directions"][0])
    return graph


def route(graph, start, end, duration):
    """Solve a fixed-length path by backward reachability over room and time."""
    layers = [{end}]
    for _ in range(duration):
        layers.append({src for dest in layers[-1] for src in graph.predecessors(dest)})
    room = start
    for remaining in reversed(layers[:-1]):
        dest = next((d for d in graph[room] if d in remaining), None)
        if dest is None:
            raise ValueError("no route at the required duration")
        yield {"cmd": graph[room][dest]["cmd"], "from": room, "to": dest}
        room = dest


def append_move(steps, here, dest, turn):
    """A changed destination flag makes this arrival a required waypoint."""
    if steps and steps[-1].get("extend"):
        step = steps[-1]
        step["duration"] += 1
        step["end"] = dest
    else:
        step = {"start": here, "end": dest, "duration": 1}
        steps.append(step)
    step["extend"] = not any(
        o["id"] == dest and (o["set"] or o["cleared"]) for o in turn["objects"]
    )

"""Extract directed V3 room graphs with predicate and instruction evidence."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

import networkx as nx

from tools import action_model, action_sites, dispatch, model, transitions, world


def rooms_for(rows, fields):
    """Infer the room container from the modal parent of exit owners."""
    owners = {r["object"] for r in rows}
    counts = Counter(fields[f"parent:{obj}"]["initial"] for obj in owners)
    counts.pop(0, None)
    if not counts:
        return owners
    root = counts.most_common(1)[0][0]
    return {
        int(k.split(":")[1])
        for k, v in fields.items()
        if k.startswith("parent:") and v["initial"] == root
    }


def predicate(fn, pc, truth):
    """Preserve unresolved branch evidence rather than assuming success."""
    atom = fn["tests"][str(pc)]["value"]
    expr = fn["defs"].get(str(atom.get("ref")), {})
    op = expr.get("op")
    args = expr.get("args", [])
    test = {"pc": pc, "truth": truth}
    if op in ("zero", "inside", "eq_any", "signed_lt", "signed_gt", "has_bits"):
        if args and all("word" in a for a in args[1:]):
            source = transitions.source(fn, args[0])
            if source and "*" not in source:
                test.update(field=source, op=op, values=[a["word"] for a in args[1:]])
    elif op == "attribute" and all("word" in a for a in args):
        test.update(
            field=transitions.location(expr), op="zero", values=[], truth=not truth
        )
    return test


def guards(fn, pc):
    """Conjunction of tests dominating a program point."""
    return [predicate(fn, p, t) for p, t in fn["guards"].get(str(pc), [])]


def returns(fn, rooms):
    """Include literal room returns in blocks and taken branches."""
    for block, exit_ in fn["exits"].items():
        pc = fn["blocks"][block][-1]
        dest = exit_.get("return", {}).get("word")
        if dest in rooms:
            tests = guards(fn, pc)
            if str(pc) in fn["tests"]:
                tests.append(predicate(fn, pc, not fn["tests"][str(pc)]["nonzero"]))
            yield dest, pc, tests
    for pc, test in fn["tests"].items():
        dest = test["taken"].get("return", {}).get("word")
        if dest in rooms:
            yield dest, int(pc), guards(fn, int(pc)) + [
                predicate(fn, int(pc), test["nonzero"])
            ]


def exits(row, rooms, functions, opened):
    """Preserve alternative return sites as separate edges."""
    if row.get("to") in rooms:
        tests = []
        if "condition" in row:
            tests.append(
                {"field": row["condition"], "op": "zero", "values": [], "truth": False}
            )
        if "door" in row:
            tests.append(
                {
                    "field": f"attribute:{row['door']}:{opened}",
                    "op": "zero",
                    "values": [],
                    "truth": False,
                }
                if opened is not None
                else {"door": row["door"]}
            )
        yield dict(row, kind="property", guards=tests)
    elif "routine" in row:
        fn = functions.get(str(row["routine"]))
        if fn:
            for dest, pc, tests in returns(fn, rooms):
                yield dict(row, kind="routine", to=dest, pc=pc, guards=tests)


def sources(tests, rooms):
    """Intersect room literals from all dominating comparisons."""
    allowed = set(rooms)
    bound = False
    for test in tests:
        if test.get("field") == "global:0" and test["op"] == "eq_any":
            if test["truth"]:
                allowed.intersection_update(test["values"])
                bound = True
            else:
                allowed.difference_update(test["values"])
    return sorted(allowed) if bound else []


def player_moves(ir, rooms, roles, sites):
    """Restrict movement helpers to the actor that receives a taken object."""
    players = {
        site["value"]
        for form in ir["grammar"]["forms"]
        if any(t["template"] == "get <direct>" for t in form["templates"])
        for site in sites[form["routine"]]
        if site["op"] == "move" and site["object"] == "direct"
    }
    moves = defaultdict(list)
    for owner in ir["functions"]:
        for move in action_model.movement_calls(ir["functions"], int(owner), rooms):
            obj = move["object"]
            if (
                obj.get("word") in players
                or roles.get(obj.get("global", {}).get("slot")) == "actor"
            ):
                moves[int(owner)].append(move)
    return moves


def transfers(ir, rooms, moves):
    """Recover room-specific commands and callback transfers."""
    functions = ir["functions"]
    templates = defaultdict(set)
    for form in ir["grammar"]["forms"]:
        templates[form["routine"]].update(
            t["template"] for t in form["templates"] if t["template"]
        )
    for owner, calls in moves.items():
        fn = functions[str(owner)]
        for move in calls:
            tests = guards(fn, move["call"])
            for source in sources(tests, rooms):
                yield dict(
                    move,
                    object=source,
                    kind="action" if int(owner) in templates else "callback",
                    guards=tests,
                    templates=sorted(templates[int(owner)]),
                )


def bind_direction(edge, direct):
    """A motion command binds the parser direct object to its direction number."""
    for test in edge["guards"]:
        if (
            direct is not None
            and test.get("field") == f"global:{direct}"
            and test["op"] == "eq_any"
        ):
            test["direction"] = int(edge["field"].split(":")[2])


def arrivals(ir, roots, rooms, moves):
    """Index potential arrival redirects by callback owner."""
    result = defaultdict(list)
    for owner, labels in roots.items():
        for label in labels:
            if not label.startswith("property:"):
                continue
            _, obj, prop = label.split(":")
            if int(obj) in rooms and prop not in ir["grammar"]["directions"]:
                for move in moves.get(owner, []):
                    tests = guards(ir["functions"][str(owner)], move["call"])
                    result[int(obj)].append(dict(move, guards=tests))
    return result


def direction_edges(ir, rows, rooms, opened, redirects):
    """Resolve the direction table and compose room-entry alternatives."""
    edges = []
    unresolved = []
    for row in rows:
        if row["object"] not in rooms:
            continue
        choices = list(exits(row, rooms, ir["functions"], opened))
        if not choices:
            unresolved.append(row)
        for edge in choices:
            edges.append(edge)
            for jump in redirects[edge["to"]]:
                edges.append(
                    dict(
                        edge,
                        kind="redirect",
                        via=edge["to"],
                        to=jump["to"],
                        redirect=jump,
                        guards=edge["guards"] + jump["guards"],
                    )
                )
    return edges, unresolved


def bind_parser(edges, roles):
    """Resolve direction codes and mark other parser slots as transient."""
    direct = {v: k for k, v in roles.items()}.get("direct")
    parser_fields = {
        f"global:{k}" for k, v in roles.items() if v in ("direct", "indirect")
    }
    for edge in edges:
        if edge["kind"] == "routine":
            bind_direction(edge, direct)
        for test in edge["guards"]:
            if test.get("field") in parser_fields and "direction" not in test:
                test["parser"] = True


def compile_graph(ir, roots, fields):
    """Build a static overapproximation without execution or guide data."""
    rows = list(model.exits(fields, ir["grammar"]["directions"]))
    rooms = rooms_for(rows, fields)
    sites = action_sites.compile_sites(ir)
    opened = action_sites.open_bit(ir, sites)
    roles = action_sites.handler_index(ir)[2]
    moves = player_moves(ir, rooms, roles, sites)
    edges, unresolved = direction_edges(
        ir, rows, rooms, opened, arrivals(ir, roots, rooms, moves)
    )
    edges.extend(transfers(ir, rooms, moves))
    bind_parser(edges, roles)
    return {
        "story_sha256": ir["story_sha256"],
        "rooms": {str(n): ir["objects"][str(n)] for n in sorted(rooms)},
        "edges": edges,
        "unresolved": unresolved,
    }


def extract(story, solver):
    """Lift grammar, object callbacks and direction routines."""
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(solver, story, data, fields, ["--handlers"])
    return compile_graph(ir, roots, fields)


def gates(graph, start):
    """Find unavoidable door crossings on paths from an actor's initial room."""
    net = nx.DiGraph()
    net.add_node(start)
    for edge in graph["edges"]:
        src, dst = edge["object"], edge["to"]
        if edge.get("door"):
            nx.add_path(net, [src, (src, edge["door"]), dst])
        else:
            net.add_edge(src, dst)
    tree = nx.immediate_dominators(net, start)
    for dest in tree:
        if isinstance(dest, int):
            node = dest
            while node != start:
                node = tree[node]
                if isinstance(node, tuple):
                    yield dest, node[1]


def route(graph, start, end):
    """Return an optimistic shortest itinerary with all parallel edge alternatives."""
    net = nx.DiGraph()
    net.add_nodes_from(map(int, graph["rooms"]))
    pairs = defaultdict(list)
    for edge in graph["edges"]:
        pair = edge["object"], edge["to"]
        net.add_edge(*pair)
        pairs[pair].append(edge)
    path = nx.shortest_path(net, start, end)
    return [pairs[pair] for pair in zip(path, path[1:])]


def dot(graph):
    """Render directed alternatives, preserving guards and provenance in tooltips."""
    yield 'digraph rooms { graph [overlap=false, splines=true, bgcolor="#f7fafc", pad=0.3];'
    yield (
        'node [shape=box, style="rounded,filled", fillcolor="white", '
        'color="#94a3b8", fontname="Helvetica"];'
    )
    yield 'edge [fontname="Helvetica", fontsize=9, arrowsize=0.6];'
    for obj, name in graph["rooms"].items():
        yield f'{obj} [label={json.dumps(f"{obj}  {name}")}];'
    grouped = defaultdict(list)
    for edge in graph["edges"]:
        grouped[edge["object"], edge["to"], edge["kind"]].append(edge)
    for (src, dst, kind), edges in grouped.items():
        label = ", ".join(
            sorted(
                {
                    (e.get("directions") or e.get("templates") or [kind])[0]
                    for e in edges
                }
            )
        )
        color = {
            "callback": "#0f766e",
            "action": "#7c3aed",
            "redirect": "#b91c1c",
            "routine": "#0369a1",
        }.get(kind, "#b45309" if any(e["guards"] for e in edges) else "#64748b")
        tip = json.dumps(json.dumps([e["guards"] for e in edges]))
        yield f'{src} -> {dst} [color="{color}",label={json.dumps(label)},tooltip={tip}];'
    yield "}"


def main(argv=None):
    """Write graph JSON, DOT or a route with candidate prerequisites."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--dot", action="store_true")
    modes.add_argument("--route", type=int, nargs=2)
    args = parser.parse_args(argv)
    graph = extract(args.story, args.solver)
    if args.dot:
        print(*dot(graph), sep="\n")
    else:
        print(json.dumps(route(graph, *args.route) if args.route else graph))


if __name__ == "__main__":
    main()

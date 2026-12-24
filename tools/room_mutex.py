"""Enumerate correlated Planetfall projections without a guide or VM trace."""

import argparse
from collections import deque
from itertools import combinations, pairwise
from math import prod
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm
import z3

from tools import finite, finite_plan, room_history, symbolic


def project(model, keys):
    """Drop untracked guards but retain simultaneous writes, including deletes."""
    rules = {}
    for row in model["rules"]:
        relation = finite_plan.Relation(row)
        if not relation.accepts():
            continue
        if keys.intersection(relation.deltas):
            raise ValueError("arithmetic field outside assignment projection")
        effects = {k: v for k, v in relation.effects.items() if k in keys}
        if not effects:
            continue
        guards = [test for k, test in relation.guards.items() if k in keys]
        signature = (frozenset(guards), frozenset(effects.items()))
        rules[signature] = finite_plan.Relation({"guards": guards, "effects": effects})
    return list(rules.values())


def closure(model, keys):
    """Return all reachable tuples and their directed transition graph."""
    rules = project(model, keys)
    start = frozenset((k, model["initial"][k]) for k in keys)
    graph = nx.DiGraph()
    graph.add_node(start)
    queue = deque([start])
    with tqdm(unit="state") as progress:
        while queue:
            node = queue.popleft()
            state = dict(node)
            for rule in rules:
                writes = rule.forward(state)
                if writes:
                    child = frozenset((state | writes).items())
                    if child not in graph:
                        queue.append(child)
                    if child != node:
                        graph.add_edge(node, child)
            progress.update()
    return start, graph


def exclusions(graph):
    """Compute the minimal absent pairs and triples by intersecting state sets."""
    support = {}
    for i, state in enumerate(graph):
        for fact in state:
            support[fact] = support.get(fact, 0) | (1 << i)
    pairs = []
    triples = []
    for a, b in combinations(sorted(support), 2):
        if a[0] == b[0]:
            continue
        joint = support[a] & support[b]
        if not joint:
            pairs.append([a, b])
            continue
        for c, bits in support.items():
            if (
                c[0] > b[0]
                and not bits & joint
                and bits & support[a]
                and bits & support[b]
            ):
                triples.append([a, b, c])
    return {
        "cartesian": prod(
            sum(k == key for k, _ in support) for key in dict(next(iter(graph)))
        ),
        "reachable": len(graph),
        "mutex": pairs,
        "triples": sorted(triples),
    }


def orders(start, graph, goals):
    """Regress the joint goal and propagate first-achievement orders to it."""
    winners = {state for state in graph if goals <= state}
    if not winners:
        return []
    viable = set(winners)
    for layer in nx.bfs_layers(graph.reverse(copy=False), list(winners)):
        viable.update(layer)
    queue = deque([(start, ())])
    seen = set()
    result = set()
    while queue:
        state, order = queue.popleft()
        if state not in viable:
            continue
        added = tuple(
            sorted(
                k for k, _ in goals & state if all(k not in group for group in order)
            )
        )
        if added:
            order = order + (added,)
        if state in winners:
            result.add(order)
        elif (state, order) not in seen:
            seen.add((state, order))
            queue.extend((child, order) for child in graph[state])
    return sorted(result)


def lift_check(fields, ir):
    """Test the exit guards immediately after the selector stores and callback."""
    compiler = symbolic.Compiler({"fields": fields, "functions": ir["functions"]})
    memory = symbolic.ENTRY
    solver = z3.Solver()
    for effect in ir["functions"]["41402"]["effects"]:
        if effect["pc"] in (41437, 41440):
            memory, checks = compiler.memory.store(
                memory, effect["op"], [symbolic.word(a["word"]) for a in effect["args"]]
            )
            solver.add(*checks)
    arrival = compiler.summary(77584, 0).bind(memory, [], [])
    if (
        compiler.unsupported
        or solver.check() != z3.sat
        or solver.check(z3.Not(arrival.live)) != z3.unsat
    ):
        raise ValueError("incomplete lift transition")

    def enabled(state):
        return z3.And(
            *(
                compiler.memory.read(state, key) != 0
                for key in ("attribute:119:11", "global:174")
            )
        )

    return {
        "immediate": str(solver.check(enabled(memory))),
        "callback_blocks": str(solver.check(z3.Not(enabled(arrival.memory)))),
    }


BLOCKS = {"global:55": {13}, "global:59": {115, 131}}


def schedule(graph, steps, allowed):
    """Erase order inside one contiguous region and minimize mapped travel."""
    groups = {
        key: [step for step in steps if step[0] in rooms]
        for key, rooms in BLOCKS.items()
    }
    positions = [
        i
        for i, step in enumerate(steps)
        if any(step[0] in rooms for rooms in BLOCKS.values())
    ]
    if not all(groups.values()) or len(positions) != positions[-1] - positions[0] + 1:
        raise ValueError("expected contiguous repair blocks")
    before = steps[: positions[0]]
    after = steps[positions[-1] + 1 :]
    candidates = []
    for order in allowed:
        if order[0] != ("global:117",) or any(len(group) != 1 for group in order):
            continue
        keys = [group[0] for group in order[1:]]
        region = [step for key in keys for step in groups[key]]
        distance = sum(
            len(room_history.itinerary(graph, a[0], b[0], set()))
            for a, b in pairwise([before[-1], *region, after[0]])
            if a[0] != b[0]
        )
        candidates.append((distance, keys, region))
    if not candidates:
        raise ValueError("no supported repair order")
    distance, keys, region = min(candidates)
    return before + region + after, {
        "order": keys,
        "distance": distance,
        "candidates": len(candidates),
    }


def analyze(args):
    """Keep projection exclusions separate from local instruction proofs."""
    lifted = room_history.lift(args)
    fields, ir, graph, goal, _, _ = lifted
    story = args.target / "planetfall.z3"
    model = finite.compile_ir(story, args.solver, story.read_bytes(), fields, ir)
    flags = {g["field"] for g in goal["guards"] if g["field"].startswith("global:")}
    start, repairs = closure(model, flags | {"parent:46", "parent:84", "parent:92"})
    _, lift = closure(
        model,
        {
            "global:153",
            "parent:19",
            "attribute:119:19",
            "attribute:119:11",
            "global:174",
        },
    )
    report = {
        "story_sha256": ir["story_sha256"],
        "projection": {
            "repairs": exclusions(repairs),
            "lift": exclusions(lift),
            "orders": orders(start, repairs, {(k, 1) for k in flags}),
        },
        "local": lift_check(fields, ir),
    }

    if args.fixture:
        steps = json.loads(args.fixture.read_text(encoding="utf8"))
        ordered, report["schedule"] = schedule(
            graph, steps, report["projection"]["orders"]
        )
        report["history"] = room_history.reconstruct(args, lifted, ordered)
    return report


def main(argv=None):
    """Print the private projection audit."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--fixture", type=Path)
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    parser.add_argument("--horizon", type=int, default=16)
    parser.add_argument("--seed", type=int, default=1)
    print(json.dumps(analyze(parser.parse_args(argv))))


if __name__ == "__main__":
    main()

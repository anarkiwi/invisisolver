"""Learn Planetfall causal links from one verified solution and reschedule it."""

from collections import defaultdict
from itertools import combinations
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from tools import (
    joint_replay,
    finite_plan,
    model,
    order_ir,
    panel,
    plan_study,
    recursive_search,
    recursive_replay,
    room_history,
    world,
)


def predicates(compiler, cycles):
    """Group global values by their answers to the lifted comparisons."""
    tests = defaultdict(list)
    seen = set()
    for row in compiler.rules:
        for guard in row["guards"]:
            key = guard[0]
            if key.startswith("global:") and key != "global:0":
                token = json.dumps(guard, sort_keys=True)
                if token not in seen:
                    tests[key].append(finite_plan.normalize([guard])[key])
                    seen.add(token)
    for cycle in cycles:
        for name in ("request", "actual", "counter"):
            tests[cycle[name]] = []
    return tests


def blocks(turns):
    """Keep consecutive callback waits with the triggering input."""
    start = 1
    for i in range(2, len(turns)):
        if turns[i]["command"] != "wait":
            yield start, turns[start:i]
            start = i
    yield start, turns[start:]


def contracts(fields, turns, tests):
    """Recover observed inputs and effects at prompt boundaries."""
    addresses = order_ir.projection(fields, turns, [], tests)
    relevant = set().union(*addresses.values())
    state = {k: fields[k]["initial"] for k in relevant}
    state.update((k, v) for k, _, v in model.deltas(turns[0]))
    for i, block in tqdm(blocks(turns), desc="contracts", unit="block"):
        reads, writes = order_ir.transition(block, addresses)
        effects = {}
        for key in sorted(relevant.intersection(writes)):
            before, after = state[key], writes[key]
            if before != after and (
                not tests.get(key)
                or any(
                    finite_plan.matches(before, t) != finite_plan.matches(after, t)
                    for t in tests[key]
                )
            ):
                effects[key] = after
        reads.update(k for k in effects if k.startswith("parent:"))
        yield i, {
            "commands": [t["command"] for t in block],
            "needs": {k: state[k] for k in sorted(reads)},
            "effects": effects,
        }
        state.update(writes)


def link(graph, a, b, kind, key):
    """Retain all justifications for a precedence edge."""
    if a != b:
        if not graph.has_edge(a, b):
            graph.add_edge(a, b)
        graph[a][b].setdefault(kind, []).append(key)


def dependencies(actions):
    """Protect every observed read from competing writes on either side."""
    graph = nx.DiGraph()
    graph.add_nodes_from(actions)
    latest = {}
    readers = defaultdict(set)
    for i, action in actions.items():
        for key in action["needs"]:
            if key in latest:
                link(graph, latest[key], i, "supports", key)
            readers[key].add(i)
        for key in action["effects"]:
            if key in latest:
                link(graph, latest[key], i, "overwrites", key)
            for reader in readers.pop(key, ()):
                link(graph, reader, i, "protects", key)
            latest[key] = i
    return graph


def interactions(actions, turns, report):
    """Use observed counter resets before incidental object changes."""
    entrance = report["entrances"][0]["room"]
    resets = {r["field"]: r["value"] for r in report["hazards"]["resets"]}
    for i, block in blocks(turns):
        action = actions[i]
        steps = action["steps"] = []
        room = action["needs"]["global:0"]
        if room == entrance:
            continue
        command = block[0]["command"]
        if command not in room_history.COMPASS and command != "wait":
            steps.append([room, command, None])
        waits = [t for t in block if t["command"] == "wait"]
        if waits:
            after = action["effects"].get("global:0", room)
            goals = [
                (k, v)
                for t in waits
                for k, _, v in model.deltas(t)
                if resets.get(k) == v
            ]
            steps.append(
                [after, None, goals[-1] if goals else room_history.event(waits)]
            )


def schedule(graph):
    """Prefer the latest demonstrated vertex among the currently enabled ones."""
    return list(nx.lexicographical_topological_sort(graph, key=lambda i: -i))


def evidence(graph, actions, actor):
    """Index custody intervals separately from travel and record proven reversals."""
    order = schedule(graph)
    position = {node: i for i, node in enumerate(order)}
    custody = defaultdict(list)
    for node in order:
        action = actions[node]
        for field, after in action["effects"].items():
            if field.startswith("parent:") and field != actor:
                users = sorted(
                    j
                    for j, edge in graph[node].items()
                    if field in edge.get("supports", ())
                )
                custody[field].append(
                    {"writer": node, "parent": after, "readers": users}
                )
    return {
        "custody": custody,
        "covers": sorted(nx.transitive_reduction(graph).edges),
        "reversed": [
            (a, b)
            for a, b in combinations(sorted(graph), 2)
            if position[a] > position[b]
        ],
    }


def compile_graph(args, analysis):
    """Trace a single training seed and verify the alternative linearization."""
    compiler, _, terminal, report = analysis
    story, guide = plan_study.inputs(args.target, "planetfall")
    commands = json.loads(
        plan_study.invoke([args.solver, story, "--planetfall", guide, str(args.seed)])
    )["commands"]
    room_history.confirm(args, commands, terminal, report["target"])
    turns = panel.trace_report(args.solver, story, args.seed, commands, ["--accesses"])[
        "turns"
    ]
    tests = predicates(compiler, report["cycles"])
    actions = dict(contracts(world.inventory(story.read_bytes()), turns, tests))
    interactions(actions, turns, report)
    graph = dependencies(actions)
    order = schedule(graph)
    room_history.confirm(
        args,
        [cmd for i in order for cmd in actions[i]["commands"]],
        terminal,
        report["target"],
    )
    return {
        "seed": args.seed,
        "story": report["story_sha256"],
        "actions": actions,
        "edges": list(graph.edges(data=True)),
        **evidence(graph, actions, compiler.actor),
    }


def release(actions, body, last, player):
    """Find the latest simultaneous custody interval for the loop's carried inputs."""
    items = {
        k
        for a in body
        for k, v in a["needs"].items()
        if k.startswith("parent:") and v == player
    }
    held = set()
    deadline = None
    for i, action in enumerate(actions):
        before = held == items
        for key in items.intersection(action["effects"]):
            if action["effects"][key] == player:
                held.add(key)
            else:
                held.discard(key)
        if i > last and before and held != items and action["steps"]:
            deadline = i
    if deadline is None:
        raise ValueError("no later release of loop inputs")
    return deadline, sorted(items)


def repeat(actions, cycle):
    """Infer a repeatable round trip and the last relinquishment of its vessel."""
    counter = cycle["counter"]
    deliveries = [
        i
        for i, a in enumerate(actions)
        if counter in a["effects"]
        and a["needs"].get(counter) == a["effects"][counter] + 1
    ]
    if len(deliveries) < 2:
        raise ValueError("need repeated delivery evidence")
    first, second = deliveries[:2]

    def source(end):
        return min(
            i
            for i in range(end)
            if actions[i]["needs"]["global:0"] == cycle["source"]
            and actions[i]["steps"]
            and (end == first or i > first)
        )

    start = source(first)
    stop = source(second)
    body = actions[start:stop]
    deadline, items = release(actions, body, deliveries[-1], cycle["player"])
    if cycle["vessel"] not in items:
        raise ValueError("missing vessel custody")
    return body, deadline, len(deliveries), items


def adapt(args, compiler, actions, cycle):
    """Instantiate the observed loop using the new game's counter."""
    counter = cycle["counter"]
    init = next(i for i, a in enumerate(actions) if counter in a["effects"])
    prefix = [cmd for a in actions[: init + 1] for cmd in a["commands"]]
    state = joint_replay.prompt(args, compiler, prefix)
    body, end, count, items = repeat(actions, cycle)
    required = state[counter]
    if required < count:
        raise ValueError("shorter cycle not supported")
    before = actions[end]["commands"][0]
    actions[end:end] = body * (required - count)
    return {
        "field": counter,
        "observed": count,
        "required": required,
        "before": before,
        "carried": items,
    }


def solve(args, analysis, learned):
    """Schedule from stored links and rebuild the itinerary without a guide."""
    compiler, _, _, report = analysis
    if report["story_sha256"] != learned["story"]:
        raise ValueError("different story")
    nodes = {int(i): a for i, a in learned["actions"].items()}
    graph = nx.DiGraph()
    graph.add_nodes_from(nodes)
    graph.add_edges_from(learned["edges"])
    order = schedule(graph)
    actions = [nodes[i] for i in order]
    cycles = [adapt(args, compiler, actions, c) for c in report["cycles"]]
    steps = [step for a in actions for step in a["steps"]]
    result = recursive_replay.evaluate(args, analysis, steps)
    result.update(order=order, cycles=cycles)
    return result


def main(argv=None):
    """Save a training graph or solve directly from its serialized constraints."""
    parser = room_history.parser_for(__doc__)
    parser.add_argument("output", type=int)
    parser.add_argument("--limit", type=int, default=10000)
    parser.add_argument("--graph", type=Path)
    args = parser.parse_args(argv)
    args.story = args.target / "planetfall.z3"
    args.wait_limit = args.horizon
    analysis, _ = recursive_search.analyze(args)
    if args.graph:
        result = solve(
            args, analysis, json.loads(args.graph.read_text(encoding="utf8"))
        )
    else:
        result = compile_graph(args, analysis)
    print(json.dumps(result))


if __name__ == "__main__":
    main()

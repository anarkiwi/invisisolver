"""Infer joint repair, transport and final entrance requirements from a V3 output."""

from collections import defaultdict

import networkx as nx
from tqdm import tqdm

from tools import (
    finite_plan,
    joint_actor,
    joint_inventory,
    joint_motion,
    joint_plan,
    joint_remote,
    location_events,
    location_ir,
    room_closure,
    room_map,
)


def barriers(compiler, arcs):
    """Cut edges that require a change produced by the same registered callback."""
    edges = defaultdict(list)
    for arc in arcs:
        if arc.source != arc.target:
            edges[arc.source, arc.target].append(arc)
    callbacks = defaultdict(set)
    for _, callback, writes in location_events.triggers(compiler):
        for field in writes:
            callbacks[field].add(callback)
    blocked = defaultdict(dict)
    for edge, alternatives in edges.items():
        shared = None
        for arc in alternatives:
            changes = {
                cb: test
                for test in arc.rule.get("guards", ())
                if test[0] in callbacks
                and not finite_plan.matches(compiler.initial[test[0]], test)
                for cb in callbacks[test[0]]
            }
            shared = (
                changes
                if shared is None
                else {k: v for k, v in shared.items() if k in changes}
            )
        for callback, test in shared.items():
            blocked[callback][edge] = test
    return nx.DiGraph(list(edges)), blocked


def gates(compiler, arcs, destinations):
    """Identify goal sites disconnected by holding a callback's exit fields fixed."""
    graph, blocked = barriers(compiler, arcs)
    reachable = nx.descendants(graph, 0)
    for callback, cut in blocked.items():
        open_graph = nx.restricted_view(graph, [], cut)
        before = nx.descendants(open_graph, 0)
        lost = (reachable - before) & destinations
        if lost:
            for (source, target), test in cut.items():
                if source in before and target not in before:
                    plan = joint_motion.recover(compiler, arcs, test)
                    if plan and plan["room"] not in before:
                        plan = None
                    yield {
                        "callback": callback,
                        "source": source,
                        "target": target,
                        "test": test,
                        "required_for": sorted(lost),
                        "motion": plan,
                    }


def sites(compiler, arcs, tests):
    """Group alternative grounded writers of each terminal predicate by room."""
    for test in tests:
        key = test[0]
        rooms = {
            a.source
            for a in arcs
            if a.source == a.target
            and a.commands
            and key in a.rule.get("effects", {})
            and finite_plan.matches(a.rule["effects"][key], test)
        }
        for room in sorted(rooms):
            rows = list(
                joint_plan.relevance(
                    list(joint_plan.local_actions(compiler, arcs, room)), [test]
                )
            )
            actors = []
            for field in sorted({k for r in rows for k in joint_plan.consumed(r)}):
                if plan := joint_actor.recover(compiler, field):
                    actors.append(plan)
            yield {"room": room, "test": test, "rows": rows, "actors": actors}


def derive(args):
    """Use a labelled output and boot state only, before reading any fixture."""
    compiler, arcs, _, ir = location_ir.compile_story(args)
    return derive_from(compiler, arcs, ir, args.output)


def derive_from(compiler, arcs, ir, output):
    """Share the lifted image across analyses without re-reading a trace."""
    index = compiler.index
    terminal, _ = room_closure.terminal(index, ir, output)
    if not terminal["equivalent"]:
        raise ValueError("unverified terminal condition")
    (target,) = {
        int(r.split(":")[1]) for r in terminal["roots"] if r.startswith("property:")
    }
    tests = [
        (g["field"], g.get("in", g.get("not_in")), "in" in g)
        for g in terminal["guards"]
        if g["field"] in index.fields
    ]
    repairs = list(
        sites(compiler, arcs, tqdm(tests, desc="regress output", unit="guard"))
    )
    report = analyze(compiler, arcs, target, tests, repairs)
    graph = room_map.compile_graph(ir, index.roots, index.fields)
    return compiler, graph, terminal, {"story_sha256": ir["story_sha256"], **report}


def entrances(compiler, arcs, target, tests):
    """Conjoin the terminal conditions with each final exit's requirements."""
    for arc in arcs:
        if arc.target == target and arc.source != target and arc.commands:
            needs = arc.rule["guards"] + tests
            actions = list(joint_plan.local_actions(compiler, arcs, arc.source))
            yield {
                "room": arc.source,
                "tests": needs,
                "commands": arc.commands,
                "rows": list(joint_plan.relevance(actions, needs)),
            }


def pickups(compiler, arcs, guards):
    """Follow possession requirements to their initial room and container."""
    for obj in sorted(
        {
            int(k[7:])
            for k, vs, pos in guards
            if k.startswith("access:") and pos and compiler.player in vs
        }
    ):
        for room in sorted(compiler.homes(obj)):
            goal = [f"parent:{obj}", [compiler.player], True]
            rows = list(joint_plan.local_actions(compiler, arcs, room))
            boundaries = [
                guard
                for parent in compiler.tree.path(obj)
                for guard in compiler.boundaries.get(parent, ())
            ]
            yield {
                "room": room,
                "test": goal,
                "item": obj,
                "rows": list(joint_plan.relevance(rows, [goal, *boundaries])),
            }


def analyze(compiler, arcs, target, tests, repairs):
    """Collect dependencies across room boundaries."""
    destinations = {s["room"] for s in repairs} | {target}
    cuts = list(gates(compiler, arcs, destinations))
    guards = [
        g
        for site in repairs
        for row in site["rows"]
        if site["test"][0] in row["effects"]
        for g in row["guards"]
    ]
    guards.extend(g for cut in cuts if cut["motion"] for g in cut["motion"]["guards"])
    return {
        "target": target,
        "tests": tests,
        "pools": list(joint_inventory.pools(compiler)),
        "count_limit": joint_inventory.count_limit(compiler),
        "repairs": repairs,
        "cuts": cuts,
        "entrances": list(entrances(compiler, arcs, target, tests)),
        "pickups": list(pickups(compiler, arcs, guards)),
        "remote": [
            site
            for cut in cuts
            if cut["target"] in {a.source for a in arcs if a.target == target}
            for site in joint_remote.recover(compiler, arcs, cut["test"])
        ],
    }

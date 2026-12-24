"""Derive rest and portable drink plans from failure-counter resets."""

from collections import defaultdict
from typing import NamedTuple

import networkx as nx

from tools import (
    finite_plan,
    joint_replay,
    location_events,
    model,
    room_history,
    transitions,
)


def clock(compiler):
    """Select the longest nullary action whose only store advances a timer."""
    functions = compiler.index.functions
    ticks = {
        transitions.source(fn, expr["args"][1])
        for fn in functions.values()
        for expr in fn["defs"].values()
        if expr["op"] == "sub" and "global" in expr["args"][1]
    }
    choices = []
    for form in compiler.forms:
        if form["arity"]:
            continue
        fn = functions.get(form["routine"], {})
        writes = [e for e in fn.get("effects", ()) if e["op"] != "output"]
        if len(writes) == 1 and transitions.location(writes[0]) in ticks:
            duration = transitions.update(writes[0]).get("word")
            if duration:
                choices.append((duration, form["templates"][0]["template"]))
    return max(choices)[1]


def bulk(compiler):
    """Bind the parser's universal quantifier to its unary acquisition verb."""
    return min(
        (
            t["template"].replace("<direct>", "all")
            for action in compiler.take
            for t in compiler.templates[action]
            if t["template"]
            and "<direct>" in t["template"]
            and "<indirect>" not in t["template"]
        ),
        key=lambda s: (len(s), s),
    )


def callbacks(compiler, writers):
    """Recover registered callbacks reaching a counter writer through literal calls."""
    calls = nx.DiGraph(
        (root, 2 * e["args"][0]["word"])
        for root, fn in compiler.index.functions.items()
        for e in fn["effects"]
        if e["op"] == "call" and "word" in e["args"][0]
    )
    parents = set(writers)
    for root in writers:
        if root in calls:
            parents.update(nx.ancestors(calls, root))
    for owner, pc, callback in location_events.registrations(compiler.index):
        if callback in parents:
            fn = compiler.index.functions[owner]
            yield owner, callback, fn["guards"].get(str(pc), ())


def sleep(compiler, rooms, reset):
    """Join a guarded boarding effect to an enabled reset and its inverse exit."""
    for owner, callback, branch in callbacks(compiler, reset["writers"]):
        fn = compiler.index.functions[owner]
        for room, local in rooms.items():
            for arc in local:
                row = arc.rule
                bed = row["effects"].get(compiler.actor)
                if (
                    not bed
                    or row.get("routine") != owner
                    or fn["guards"].get(str(row["pc"])) != branch
                ):
                    continue
                for leave in local:
                    if leave.rule["effects"].get(compiler.actor) == room and any(
                        k == compiler.actor and pos and vs == [bed]
                        for k, vs, pos in leave.rule["guards"]
                    ):
                        yield {
                            "room": room,
                            "bed": bed,
                            "board": arc.commands[0],
                            "leave": leave.commands[0],
                            "wait": clock(compiler),
                            "recover": bulk(compiler),
                            "guards": row["guards"],
                            "reset": [reset["field"], [reset["value"]], True],
                            "callback": callback,
                        }
                        break


def readers(compiler, arcs, local, source):
    """Bind a portable credential that makes the guarded entrance traversable."""
    for edge in arcs:
        if edge.target != source or edge.source not in local:
            continue
        for arc in local[edge.source]:
            effects = arc.rule["effects"]
            if not any(
                k in effects and finite_plan.matches(effects[k], test)
                for k, test in finite_plan.normalize(edge.rule["guards"]).items()
                if k != compiler.actor
            ):
                continue
            for k, vs, pos in arc.rule["guards"]:
                if k.startswith("access:") and pos and vs == [compiler.player]:
                    yield edge.source, int(k[7:]), arc.commands[0], edge.commands[0]


def command(arcs, key, value):
    """Resolve a single assignment to a rendered command."""
    words = {a.commands[0] for a in arcs if a.rule["effects"].get(key) == value}
    if len(words) == 1:
        return words.pop()
    return None


class Source(NamedTuple):
    """An assignment placing a consumable in a portable vessel."""

    room: int
    fill: object
    consume: dict
    item: int
    vessel: int


def sources(compiler, rooms, reset):
    """Find a dispenser that fills the held vessel consumed by a reset."""
    for row in compiler.rules:
        if (
            row["routine"] not in reset["writers"]
            or row["effects"].get(reset["field"]) != reset["value"]
        ):
            continue
        for key, where in row["effects"].items():
            if where or not key.startswith("parent:"):
                continue
            for room, local in rooms.items():
                for arc in local:
                    vessel = arc.rule["effects"].get(key)
                    if (
                        vessel
                        and [f"parent:{vessel}", [compiler.player], True]
                        in row["guards"]
                    ):
                        yield Source(room, arc, row, int(key[7:]), vessel)


def package(compiler, rooms, site, room):
    """Regress the fill guards into placement, possession and valve operations."""
    vessel = site.vessel
    field = f"parent:{vessel}"
    required = finite_plan.normalize(site.fill.rule["guards"])
    if field not in required or not required[field][2] or len(required[field][1]) != 1:
        return None
    take = command(rooms[room], field, compiler.player)
    place = command(rooms[site.room], field, next(iter(required[field][1])))
    drink = compiler.render(
        finite_plan.Relation(site.consume), site.room, [site.item], []
    )
    for key, _, _ in compiler.boundaries.get(vessel, ()):
        if key not in required:
            continue
        valves = [command(rooms[room], key, value) for value in (1, 0)]
        if all((take, place, drink, *valves)):
            return {
                "container": vessel,
                "liquid": site.item,
                "take": take,
                "load": [valves[0], place, site.fill.commands[0], take, valves[1]],
                "drink": [valves[0], *drink],
            }
    return None


def water(compiler, arcs, rooms, reset):
    """Pair an accessible source and its operations with a reset."""
    for site in sources(compiler, rooms, reset):
        for room, card, unlock, enter in readers(compiler, arcs, rooms, site.room):
            if ops := package(compiler, rooms, site, room):
                return {
                    **ops,
                    "room": room,
                    "source": site.room,
                    "card": card,
                    "unlock": unlock,
                    "enter": enter,
                    "reset": [reset["field"], [reset["value"]], True],
                }
    return None


def rest(args, compiler, plan, prefix):
    """Wait through the first observed reset, then verify exit and inventory."""
    state = joint_replay.prompt(args, compiler, prefix)
    if state[compiler.actor] != plan["room"] or not finite_plan.satisfies(
        finite_plan.normalize(plan["guards"]), state
    ):
        return None
    held = {
        k: v
        for k, v in state.items()
        if k.startswith("parent:") and v == compiler.player
    }
    tests = finite_plan.normalize([plan["reset"]])
    trial = [plan["board"]] + [plan["wait"]] * args.horizon
    turns = room_history.replay(args, prefix + trial)
    for i, turn in enumerate(turns[len(prefix) + 1 :], 1):
        state.update((k, v) for k, _, v in model.deltas(turn))
        if state[compiler.actor] != plan["bed"]:
            return None
        if finite_plan.satisfies(tests, state):
            cmds = trial[:i] + [plan["leave"], plan["recover"]]
            final = joint_replay.prompt(args, compiler, prefix + cmds)
            if final[compiler.actor] == plan["room"] and held.items() <= final.items():
                return cmds
            break
    return None


def recover(compiler, arcs, report):
    """Compile survival operations from reset evidence without replay."""
    rooms = defaultdict(list)
    for arc in arcs:
        if arc.commands and arc.source == arc.target:
            rooms[arc.source].append(arc)
    plans = {"sleep": [], "water": None}
    for reset in report["hazards"]["resets"]:
        plans["sleep"].extend(sleep(compiler, rooms, reset))
        if not plans["water"]:
            plans["water"] = water(compiler, arcs, rooms, reset)
    return plans

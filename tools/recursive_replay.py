"""Evaluate held-out Planetfall interaction blocks using the frozen dependency graph."""

from collections import defaultdict
from enum import Enum, auto
from functools import partial
from itertools import groupby
from operator import itemgetter

from tools import (
    finite_plan,
    joint_replay,
    recursive_coolant,
    recursive_safety,
    room_history,
)


def locations(report):
    """Recover only those localized operators reached in backward expansion."""
    graph = report["dependencies"]
    rooms = defaultdict(list)
    for row in graph["actions"].values():
        guards = [graph["conditions"][n]["test"] for n in row["requires"]]
        if guards and guards[-1][0] == "@room" and row["commands"]:
            rooms[guards[-1][1][0]].append(dict(row, guards=guards[:-1]))
    for row in report["access"]:
        rooms[row["room"]].append(row)
    return rooms


def local(rows):
    """Keep location-preserving steps at an interaction site."""
    return [row for row in rows if "@room" not in row["effects"]]


def single(values):
    """Do not select arbitrarily among different goals."""
    (value,) = set(values)
    return value


def pickup(rows, player):
    """Regress the unique needed transfer at an acquisition site."""
    field = single(
        k
        for row in local(rows)
        for k, v in row["effects"].items()
        if k.startswith("parent:") and v == player
    )
    return [[field, [player], True]]


def protect(report, rows, actor):
    """Resolve a protective containment alternative available at the site."""
    options = {r["effects"][actor] for r in local(rows) if actor in r["effects"]}
    target = single(
        v
        for h in report["hazards"]["hazards"]
        if h["callback"]
        for k, vs, pos in h["avoid"]
        if k == actor and pos
        for v in vs
        if v in options
    )
    return [[actor, [target], True]]


def passage(rows, target):
    """Recover the conjunction guarding the requested crossing."""
    options = [r for r in rows if r["effects"].get("@room") == target]
    first = options[0]["guards"]
    if not all(r["guards"] == first for r in options):
        raise ValueError("ambiguous exit")
    return first


def ride(compiler, site, args, prefix):
    """Regress the exit that the controller can enable from this floor."""
    state = joint_replay.prompt(args, compiler, prefix)
    for switch in site["switches"]:
        if not finite_plan.satisfies(finite_plan.normalize(switch["tests"]), state):
            return joint_replay.solve(
                compiler, dict(site, tests=switch["tests"]), [], args, prefix
            )
    raise ValueError("no requested floor")


def dose(compiler, cycle, room, args, prefix):
    """Require both transfer of the correct fluid and progress on the counter."""
    state = joint_replay.prompt(args, compiler, prefix)
    if room == cycle["source"]:
        commands = recursive_coolant.produce(cycle, state)
        state = joint_replay.prompt(args, compiler, prefix + commands)
    if (
        state[cycle["actual"]] != state[cycle["request"]]
        or state[cycle["fluid"]] != int(cycle["vessel"].split(":")[1])
        or state[cycle["vessel"]] != compiler.player
    ):
        raise ValueError("unavailable dose")
    if room == cycle["source"]:
        return commands
    commands = cycle["deliver"]
    after = joint_replay.prompt(args, compiler, prefix + commands)
    counter = cycle["counter"]
    if after[counter] != state[counter] - 1 or after[cycle["fluid"]]:
        raise ValueError("unconfirmed delivery")
    return commands


class Request(Enum):
    """Task labels distinct from all possible player inputs."""

    DOSE = auto()
    RIDE = auto()
    PICKUP = auto()
    PROTECT = auto()
    RELEASE = auto()
    PASSAGE = auto()
    TRANSFER = auto()


def mask(work, cycles):
    """Label held-out windows by fixture position without reading their text."""
    for room, entries in groupby(work, key=itemgetter(0)):
        block = list(entries)
        if room in cycles:
            yield room, Request.DOSE, None
        elif room in (93, 234):
            start = 0
            for i, (_, _, event) in enumerate(block):
                if event:
                    yield room, Request.RIDE, None
                    start = i + 1
            yield from block[start:]
        elif room == 167:
            yield room, Request.PROTECT, None
            yield block[1]
            yield room, Request.RELEASE, None
            yield block[3]
            yield room, Request.PASSAGE, None
        elif room in (50, 187):
            yield from block[:-1]
            yield room, Request.PICKUP, None
        elif room in (217, 64, 216, 16):
            if room == 16:
                yield from block[:-1]
            yield room, Request.PASSAGE, None
        elif room == 3:
            yield room, Request.TRANSFER, None
        else:
            yield from block


def objective(analysis, site, rows, kind, target):
    """Derive the held-out local conjunction from its requested operation."""
    compiler, graph, _, report = analysis
    room = site["room"]
    if kind == Request.PICKUP:
        return pickup(rows, compiler.player)
    if kind == Request.PROTECT:
        return protect(report, rows, compiler.actor)
    if kind == Request.RELEASE:
        return [[compiler.actor, [room], True]]
    if kind == Request.PASSAGE:
        dest = room_history.itinerary(graph, room, target, set())[0][1]
        return passage(rows, dest)
    site["rows"] = [
        dict(r, effects={k: v for k, v in r["effects"].items() if k != "@room"})
        for r in rows
    ]
    dest = single(
        row["effects"]["@room"]
        for row in rows
        if "@room" in row["effects"]
        and any(g[0] != compiler.actor for g in row["guards"])
    )
    return [["global:0", [dest], True]]


def replace(analysis, work):
    """Use tagged evaluation requests independently of retained literal commands."""
    compiler, _, _, report = analysis
    rooms = locations(report)
    cycles = {p[k]: p for p in report["cycles"] for k in ("source", "target")}
    blocks = list(mask(work, cycles))
    for i, (room, kind, _) in enumerate(blocks):
        rows = rooms[room]
        site = {"room": room, "rows": local(rows)}
        if kind == Request.DOSE:
            action = partial(dose, compiler, cycles[room], room)
        elif kind == Request.RIDE:
            site["switches"] = [s for s in report["switches"] if s["room"] == room]
            action = partial(ride, compiler, site)
        elif kind in (
            Request.PICKUP,
            Request.PROTECT,
            Request.RELEASE,
            Request.PASSAGE,
            Request.TRANSFER,
        ):
            target = (
                blocks[i + 1][0]
                if i + 1 < len(blocks)
                else report["entrances"][0]["room"]
            )
            site["tests"] = objective(analysis, site, rows, kind, target)
            action = partial(joint_replay.solve, compiler, site, report["tests"])
        else:
            yield blocks[i]
            continue
        yield room, action, None


def counts(steps):
    """Report literal inputs independently of checkpoint and task assistance."""
    return {
        "literals": sum(isinstance(cmd, str) for _, cmd, _ in steps),
        "events": sum(bool(event) for _, _, event in steps),
        "tasks": sum(callable(cmd) for _, cmd, _ in steps),
    }


def evaluate(args, analysis, steps):
    """Regenerate removed interactions and replay from boot in both interpreters."""
    compiler, _, _, report = analysis
    reference = list(joint_replay.itinerary(compiler, report, steps))
    retained = [
        step
        for step in reference
        if getattr(step[1], "func", None) is not joint_replay.consume
    ]
    work = list(replace(analysis, retained))
    safety = recursive_safety.Safety(compiler, report)
    replay = joint_replay.finish(args, analysis, work, safety.construct)
    replay["safety"] = safety.repairs
    return {"before": counts(reference), "after": counts(work), "replay": replay}

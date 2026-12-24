"""Regress deposits from verified arrivals, repairing rejected return routes."""

from copy import copy
from dataclasses import dataclass, replace
import subprocess

import networkx as nx

from tqdm import tqdm

from tools import (
    story_vehicle,
    story_interlocks,
    story_freight,
    story_barriers,
    finite_plan,
    location_ir,
    story_effects,
    model,
    panel,
)

PLANNING_ERRORS = (
    ValueError,
    StopIteration,
    subprocess.CalledProcessError,
    nx.NetworkXException,
)


@dataclass
class Prompt:
    """A replayable checkpoint including visit history."""

    commands: list
    state: dict
    room: int

    def advance(self, turn, index, commands):
        """Apply simultaneous updates only after a complete interpreter turn."""
        self.state.update((k, v) for k, _, v in model.deltas(turn))
        self.room = self.state[location_ir.HERE]
        self.state[f"@visited:{self.room}"] = 1
        self.commands = commands[:index]


def replay(args, start, commands, steps):
    """Match a movement against the actual room before considering its suffix."""
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    point = Prompt(start.commands, start.state.copy(), start.room)
    i = len(start.commands)
    for arc in steps:
        while (
            i < len(commands)
            and arc.commands
            and commands[i] != arc.commands[0]
            and commands[i].startswith("drop ")
        ):
            i += 1
            point.advance(turns[i], i, commands)
        end = i + len(arc.commands)
        while i < end:
            i += 1
            if i >= len(turns):
                return point, arc
            point.advance(turns[i], i, commands)
        if arc.rule.get("completion"):
            while (
                i < len(commands)
                and commands[i] == arc.rule["standby"]
                and not all(
                    point.state[k] == v for k, v in arc.rule["completion"].items()
                )
            ):
                i += 1
                point.advance(turns[i], i, commands)
        for key in arc.rule.get("interrupts", ()):
            if (
                not point.state[key]
                and i < len(commands)
                and commands[i] == arc.rule["interrupts"][key]
            ):
                i += 1
                point.advance(turns[i], i, commands)
        if arc.source and arc.source != arc.target and point.room != arc.target:
            return point, arc
    return point, None


def route(table, start, rejected):
    """Remove falsified room edges only for the current acquisition attempt."""
    current = table.estimate.resume(table, start.state, start.room)
    current.incoming = copy(table.incoming)
    for source, dest in rejected:
        current.incoming[dest] = [
            i for i in current.incoming[dest] if table.arcs[i].source != source
        ]
    return current


def attempt(args, table, point, test):
    """Resume at a failed crossing when its prefix already obtained the cargo."""
    rejected = set()
    while True:
        current = route(table, point, rejected)
        plan = current.solve(point.room, None, [test], args.limit)
        if "path" not in plan:
            return point, plan["status"]
        commands = story_effects.execute_plan(args, current, plan, point.commands)
        if not commands:
            return point, "action failed"
        steps = [table.arcs[i] for i in plan["path"]]
        point, blocked = replay(args, point, commands, steps)
        if finite_plan.matches(point.state[test[0]], test):
            return point, "verified"
        if (
            not blocked
            or blocked.source == blocked.target
            or point.room != blocked.source
        ):
            return point, "unconfirmed change"
        rejected.add((blocked.source, blocked.target))


def collect(args, table, tests, possible, budget):
    """Keep jointly confirmed deposits and discharge any visits made en route."""

    def cost(test):
        key = test[0]
        return min(
            (
                cost
                for cost, _, value in table.estimate.writers[key]
                if finite_plan.matches(value, test)
            ),
            default=float("inf"),
        )

    point = Prompt([], table.initial, 0)
    failures = {}
    order = sorted(possible, key=cost)
    point = sweep(args, table, point, order, failures)
    missing = [
        int(t[0].split(":")[1])
        for t in tests
        if t not in possible and t[0].startswith("parent:")
    ]
    point, loan = access(args, table, point, budget, missing)
    if loan:
        order.sort(key=lambda t: t[0] == f"parent:{loan}")
    point = sweep(args, table, point, order, failures)
    reached = [t for t in tests if finite_plan.matches(point.state[t[0]], t)]
    pending = [
        [
            t,
            failures.get(
                t[0], "missing producer" if t not in possible else "lost during replay"
            ),
        ]
        for t in tests
        if t not in reached
    ]
    return {"prefix": point.commands, "achieved": reached, "failed": pending}


def access(args, table, point, budget, missing):
    """Resolve nonlocal acquisitions and keep a return light available."""
    tests = [(f"parent:{obj}", [budget["holder"]], True) for obj in budget["items"]]
    try:
        point, lights = story_freight.convert(args, table, point, budget, missing)
    except PLANNING_ERRORS:
        lights = None
    for exchange in table.compiler.exchanges:
        try:
            revised = recover(args, table, point, tests, exchange)
        except (ValueError, subprocess.CalledProcessError):
            continue
        if revised is not point:
            point = revised
    loan = lights[1] if lights else None
    try:
        point = story_vehicle.deliver(
            story_freight.Trip(args, table, point), budget, missing, loan
        )
    except PLANNING_ERRORS:
        return point, loan
    return point, loan


def portable(compiler, arcs, items):
    """Locate carried receivers by the exit fields and object flags they change."""
    sites = {
        owner: obj for obj, _, owner in story_barriers.roots(compiler) if obj in items
    }
    exits = {}
    for arc in arcs:
        if arc.source != arc.target:
            for key, _, _ in arc.rule.get("guards", ()):
                exits.setdefault(key, set()).add(arc.source)
    for arc in list(arcs):
        obj = sites.get(arc.rule.get("routine"))
        effects = arc.rule.get("effects", {})
        if not obj or not arc.commands or arc.source != arc.target:
            continue
        gate = exits.keys() & effects.keys()
        reveals = [
            item
            for item in items
            if item != obj
            and any(
                k.startswith(f"attribute:{item}:") and v == 0 and compiler.initial[k]
                for k, v in effects.items()
            )
        ]
        if not gate or not reveals:
            continue
        rooms = {r for field in gate for r in exits[field]}
        rule = dict(
            arc.rule,
            guards=[*arc.rule["guards"], (f"parent:{obj}", [compiler.player], True)],
        )
        arcs[:] = [
            a
            for a in arcs
            if not (
                a.source == arc.source
                and a.commands == arc.commands
                and a.rule.get("routine") == arc.rule["routine"]
            )
        ]
        for room in sorted(rooms):
            arcs.append(replace(arc, source=room, target=room, rule=rule))


def unlock(compiler, arcs, items):
    """Connect initially concealed objects with their local visibility producers."""
    enabled = {}
    receivers = {owner: obj for obj, _, owner in story_barriers.roots(compiler)}
    for arc in arcs:
        for key, value in arc.rule.get("effects", {}).items():
            if not key.startswith("attribute:") or value or not compiler.initial[key]:
                continue
            obj = int(key.split(":")[1])
            if (
                not arc.commands
                or obj == receivers.get(arc.rule.get("routine"))
                or obj in location_ir.positive(finite_plan.Relation(arc.rule), "direct")
            ):
                continue
            if obj in items and arc.source in compiler.homes(obj):
                enabled.setdefault(obj, set()).add(key)
    for arc in arcs:
        if not compiler.take.intersection(arc.rule.get("actions", ())):
            continue
        for item, keys in enabled.items():
            if arc.rule["effects"].get(f"parent:{item}") == compiler.player:
                arc.rule["guards"] = [
                    *arc.rule["guards"],
                    *((key, [0], True) for key in sorted(keys)),
                ]


def withdrawals(compiler, arcs, budget):
    """Rebind pickup of deposited tools at the scoring container."""
    holder = budget["holder"]
    for item in budget["items"]:
        key = f"parent:{item}"
        pickup = next(
            (
                a
                for a in arcs
                if a.commands
                and compiler.take.intersection(a.rule.get("actions", ()))
                and a.rule["effects"].get(key) == compiler.player
            ),
            None,
        )
        if not pickup:
            continue
        guards = [
            g for g in pickup.rule["guards"] if g[0] not in (key, f"access:{item}")
        ]
        for room in sorted(compiler.homes(holder)):
            rule = dict(
                pickup.rule,
                guards=[
                    *guards,
                    (key, [holder], True),
                    (f"access:{holder}", [room], True),
                    *compiler.boundaries.get(holder, ()),
                ],
            )
            yield replace(pickup, source=room, target=room, rule=rule)


def recover(args, table, point, tests, exchange):
    """Collect released goals and return each to the terminal holder."""
    result = exchange.resolve(args, table, point)
    if not result:
        return point
    fields = {
        k
        for k, _, _ in tests
        if k.startswith("parent:") and result.state[k] in (exchange.room, exchange.box)
    }
    pickups = {}
    for arc in table.arcs:
        if table.compiler.take.intersection(arc.rule.get("actions", ())):
            for k in fields:
                if arc.rule["effects"].get(k) == table.compiler.player and arc.commands:
                    pickups.setdefault(k, arc.commands)
    commands = result.commands + [cmd for k in sorted(pickups) for cmd in pickups[k]]
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    for i in range(len(result.commands) + 1, len(commands) + 1):
        result.advance(turns[i], i, commands)
    for test in tests:
        if test[0] in fields:
            result, status = attempt(args, table, result, test)
            if status != "verified":
                return point
    return result


def sweep(args, table, point, tests, failures):
    """Revisit unresolved acquisitions after a change to the accessible inventory."""
    for test in tqdm(tests, desc="collection", unit="goal"):
        key = test[0]
        if finite_plan.matches(point.state[key], test):
            continue
        try:
            candidate, status = attempt(args, table, point, test)
            if key in failures and status in ("bounded", "exhausted"):
                candidate, status = stage(args, table, point, test)
            if status == "verified":
                prior = [t for t in tests if finite_plan.matches(point.state[t[0]], t)]
                candidate, status = restore(args, table, candidate, prior)
        except PLANNING_ERRORS:
            status = "invalid history"
        if status == "verified":
            point = candidate
        else:
            failures[key] = status
    return point


def restore(args, table, candidate, prior):
    """Restore borrowed tools to the goal holder."""
    for test in prior:
        if not finite_plan.matches(candidate.state[test[0]], test):
            candidate, status = attempt(args, table, candidate, test)
            if status != "verified":
                return candidate, status
    return candidate, "verified"


def stage(args, table, point, test):
    """Split a bounded joint query at an input sequence with multiple operands."""
    if not test[0].startswith("parent:"):
        return point, "bounded"
    item = int(test[0].split(":")[1])
    for arc in table.arcs:
        if needs := arc.rule.get("reserve"):
            if not any(
                a.source == arc.source
                and a.target in table.compiler.homes(item)
                and story_interlocks.supplies(arc, a.rule["guards"])
                for a in table.arcs
            ):
                continue
            trip = story_freight.Trip(args, table, point)
            for key, _, _ in needs:
                trip.fetch(int(key.split(":")[1]))
            trip.walk(arc.source)
            trip.issue(*arc.commands)
            trip.fetch(item)
            trip.walk(point.room)
            trip.deposit(test[1][0], item)
            if finite_plan.matches(trip.see()[test[0]], test):
                return trip.point, "verified"
    return point, "bounded"

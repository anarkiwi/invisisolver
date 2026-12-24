"""Regress simultaneous predicates through localized, grounded IR writes."""

from collections import defaultdict, deque
from copy import copy

from tools import (
    finite_plan,
    location_events,
    location_ir,
    location_plan,
    joint_inventory,
)


def consumed(row):
    """Identify a literal direct operand detached by its handler."""
    rule = finite_plan.Relation(row)
    if not location_ir.positive(rule, "indirect"):
        return
    direct = location_ir.positive(rule, "direct")
    for obj in direct:
        key = f"parent:{obj}"
        if row["effects"].get(key) == 0:
            yield key


def inputs(compiler, row):
    """Protect consumed objects and the boundaries of nested direct operands."""
    yield from row["guards"]
    for key in consumed(row):
        yield [key, [compiler.player], True]
    rule = finite_plan.Relation(row)
    if location_ir.positive(rule, "indirect"):
        return
    for obj in location_ir.positive(rule, "direct"):
        parent = compiler.tree.parent.get(obj)
        if row["effects"].get(f"parent:{obj}") == 0:
            yield [f"parent:{obj}", [parent], True]
            yield from compiler.boundaries.get(parent, ())


def tools(compiler, arcs, room):
    """Locate instrument-mediated pickups at the object being extracted."""
    for arc in arcs:
        row = arc.rule
        if arc.source != arc.target or not arc.commands:
            continue
        indirect = location_ir.positive(finite_plan.Relation(row), "indirect")
        if len(indirect) != 1:
            continue
        for key, dest in row["effects"].items():
            if dest != compiler.player or not key.startswith("parent:"):
                continue
            item = int(key.split(":")[1])
            owners = compiler.index.roots.get(row["routine"], ())
            if not any(s.startswith(f"property:{item}:") for s in owners):
                continue
            if room in compiler.homes(item):
                yield item, indirect[0], row


def local_actions(compiler, arcs, room):
    """Join registrations to unconditional callbacks and preserve other writes."""
    registrations = {
        (a.rule["routine"], a.commands): callback
        for a, callback, _ in location_events.triggers(compiler)
        if a.source == room
    }
    for arc in arcs:
        if arc.source != room or arc.target != room or not arc.commands:
            continue
        row = arc.rule
        action = dict(row, commands=arc.commands, guards=list(inputs(compiler, row)))
        callback = registrations.get((row["routine"], arc.commands))
        if callback is None:
            yield action
            continue
        for event in compiler.rules:
            if (
                event["routine"] == callback
                and not event["guards"]
                and not event.get("gaps")
            ):
                yield dict(
                    action,
                    callback=callback,
                    immediate=row["effects"],
                    effects=row["effects"] | event["effects"],
                )
    for obj, tool, row in tools(compiler, arcs, room):
        parent = compiler.tree.parent[obj]
        guards = [g for g in row["guards"] if g[0] != f"access:{obj}"] + [
            [f"parent:{tool}", [compiler.player], True],
            [f"parent:{obj}", [parent], True],
            *compiler.boundaries.get(parent, ()),
        ]
        yield dict(row, guards=guards, binding=(obj, tool), commands=())


def relevance(rows, tests):
    """Follow all compatible writers recursively, including guards on deletes."""
    writers = defaultdict(list)
    for i, row in enumerate(rows):
        for key in row["effects"].keys() | row.get("deltas", {}).keys():
            writers[key].append(i)
    pending = deque(finite_plan.normalize(tests).values())
    seen = set()
    while pending:
        test = pending.popleft()
        key = test[0]
        for i in writers[key]:
            row = rows[i]
            if i in seen or (
                key in row["effects"]
                and not finite_plan.matches(row["effects"][key], test)
            ):
                continue
            relation = finite_plan.Relation(row)
            if relation.accepts():
                seen.add(i)
                pending.extend(relation.guards.values())
                yield row


def render(compiler, room, state, row):
    """Resolve ambiguous names against the live inventory at the work site."""
    if "binding" not in row:
        return row["commands"]
    obj, tool = row["binding"]
    local = copy(compiler)
    local.lexicon = (
        {int(k[7:]): v for k, v in state.items() if k.startswith("parent:")},
        *compiler.lexicon[1:],
    )
    return local.render(finite_plan.Relation(row), room, [obj], [tool])


def regress(compiler, state, site, tests, limit):
    """Plan from one live prompt, lowering access through its actual inventory."""
    room = site["room"]
    arcs = [
        location_plan.Arc(room, room, row, render(compiler, room, state, row))
        for row in sorted(site["rows"], key=lambda row: "binding" not in row)
    ]
    table = location_plan.Table(
        [a for a in arcs if a.commands], state, compiler.rooms, compiler.boundaries
    )
    result = table.solve(room, room, tests, limit)
    if "path" not in result:
        raise ValueError((room, tests, result))
    return [table.arcs[i] for i in result["path"]]


def pickup(compiler, state, site):
    """Use a carried container when its inferred capacity permits insertion."""
    obj, room = site["item"], site["room"]
    choice = joint_inventory.carrier(compiler, state, obj)
    if not choice:
        return site
    box, form = choice
    rule = finite_plan.Relation({"actions": [form["action"]]})
    local = copy(compiler)
    local.templates = {form["action"]: form["templates"][:1]}
    cmd = local.render(rule, room, [obj], [box])
    key = f"parent:{obj}"
    row = {
        "routine": form["routine"],
        "commands": cmd,
        "guards": [
            [f"access:{obj}", [room], True],
            [f"parent:{box}", [compiler.player], True],
        ],
        "effects": {key: box},
    }
    return dict(site, test=[key, [box], True], rows=[row, *site["rows"]])

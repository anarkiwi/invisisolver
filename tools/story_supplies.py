"""Recover portable counter resets and stage them across repeated room visits."""

from copy import copy
import subprocess

from tools import finite_plan, location_ir, model, panel, recursive_hazards


def recovery(compiler, ir):
    """Match a failure counter setter to an actor-held container of handler objects."""
    for reset in recursive_hazards.recover(compiler, ir)["resets"]:
        for row in compiler.rules:
            if (
                row["routine"] not in reset["writers"]
                or row["effects"].get(reset["field"]) != reset["value"]
            ):
                continue
            for key, values, positive in row["guards"]:
                if (
                    positive
                    and values == [compiler.player]
                    and key.startswith("parent:")
                ):
                    yield from packages(compiler, row, reset, int(key.split(":")[1]))


def packages(compiler, row, reset, box):
    """Qualify item names with the container visible in the actor's inventory."""
    actor = compiler.player
    local = copy(compiler)
    parents, nouns, adjectives = compiler.lexicon
    local.lexicon = (parents | {box: actor}, nouns, adjectives)
    items = sorted(
        int(root.split(":")[1])
        for root in compiler.index.roots[row["routine"]]
        if root.startswith("property:")
    )
    for item in items:
        if parents.get(item) != box:
            continue
        use = local.render(finite_plan.Relation(row), actor, [item], [])
        if use:
            yield reset, box, use
            return


def actions(compiler, table, box, room):
    """Bind the transfer operations and any container boundary tests."""
    field = f"parent:{box}"
    take = next(
        (
            r
            for r in compiler.rules
            if r["effects"].get(field) == compiler.player
            and compiler.take.intersection(r.get("actions", ()))
        ),
        None,
    )
    drop = next(
        (
            a.rule
            for a in table.arcs
            if any(
                k.startswith("parent:") and v == a.source
                for k, v in a.rule.get("effects", {}).items()
            )
            and a.commands
            and a.commands[0].startswith("drop ")
        ),
        None,
    )
    rows = [take, drop]
    for key, values, positive in compiler.boundaries.get(box, ()):
        if positive and compiler.initial[key] not in values:
            rows.append(
                next(
                    (r for r in compiler.rules if r["effects"].get(key) in values), None
                )
            )
    return [
        compiler.render(finite_plan.Relation(r), room, [box], []) if r else ()
        for r in rows
    ]


def staging(compiler, turns, box, field):
    """Span the longest intervening excursion with one drop and retrieval."""
    state = compiler.initial.copy()
    pickup = None
    visits = {}
    spans = []
    for i, turn in enumerate(turns):
        state.update((k, v) for k, _, v in model.deltas(turn))
        room = state[location_ir.HERE]
        if state[compiler.actor] != room:
            continue
        if state[f"parent:{box}"] == room:
            pickup = i
            visits.clear()
        elif pickup is not None:
            first = visits.setdefault(room, i)
            if first < i and state[field] != compiler.initial[field]:
                spans.append((i - first, pickup, first, i, room))
    return max(spans, default=None)


def stage(args, table, commands):
    """Accept a supply detour only with an observed reset and unchanged destination."""
    if not getattr(table, "supplies", None):
        return commands
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    for reset, box, use in table.supplies:
        key = reset["field"]
        span = staging(table.compiler, turns, box, key)
        if not span:
            continue
        candidate = insert(table, commands, span, box, use)
        if not candidate:
            continue
        try:
            trace = panel.replay_trace(args.solver, args.story, args.seed, candidate)
        except (ValueError, subprocess.CalledProcessError):
            continue
        changes = [(k, v) for turn in trace for k, _, v in model.deltas(turn)]
        if (key, reset["value"]) in changes and dict(changes).get(
            location_ir.HERE
        ) == dict((k, v) for turn in turns for k, _, v in model.deltas(turn)).get(
            location_ir.HERE
        ):
            return candidate
    return commands


def insert(table, commands, span, box, use):
    """Apply all insertions in the original prompt coordinates."""
    _, pickup, drop, retrieve, room = span
    take, leave, *opening = actions(table.compiler, table, box, room)
    if not all([take, leave, *opening]):
        return None
    result = list(commands)
    result[retrieve:retrieve] = [
        *take,
        *(cmd for action in opening for cmd in action),
        *use,
    ]
    result[drop:drop] = leave
    result[pickup:pickup] = take
    return result

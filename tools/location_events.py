"""Resolve missing exit guards from verified local prompt histories."""

from collections import defaultdict
import subprocess

from tools import finite_plan, location_plan, model, panel


def demands(table, room):
    """Follow local writers backward from all outbound movement tests."""
    by_field = defaultdict(list)
    pending = []
    for arc, rule in zip(table.arcs, table.rules):
        if arc.source != room:
            continue
        if arc.target != room:
            pending.extend(rule.guards.values())
        else:
            for key in rule.effects.keys() | rule.deltas.keys():
                by_field[key].append(rule)
    seen = set()
    while pending:
        test = pending.pop()
        if test in seen:
            continue
        seen.add(test)
        for rule in by_field[test[0]]:
            if test[0] in rule.deltas or finite_plan.matches(
                rule.effects[test[0]], test
            ):
                pending.extend(rule.guards.values())
    return seen


def histories(table, room, actor, limit):
    """Consider arriving freely or inside a locally enterable object."""
    parents = {
        a.rule["effects"][actor]
        for a in table.arcs
        if a.source == a.target == room and actor in a.rule["effects"]
    }
    for obj in sorted(parents | {room}):
        result = table.solve(0, room, [(actor, [obj], True)], limit)
        if "path" not in result:
            continue
        steps = [table.arcs[i] for i in result["path"]]
        if all(len(a.commands) == a.cost for a in steps):
            yield obj, [cmd for a in steps for cmd in a.commands]


def observe(args, commands):
    """Retry shorter wait horizons when execution terminates before the limit."""
    waits = ["wait"] * args.wait_limit
    try:
        return panel.replay_trace(args.solver, args.story, args.seed, commands + waits)
    except (ValueError, subprocess.CalledProcessError):
        turns = []
        for i in range(len(waits) + 1):
            try:
                turns = panel.replay_trace(
                    args.solver, args.story, args.seed, commands + waits[:i]
                )
            except (ValueError, subprocess.CalledProcessError):
                break
        return turns


def events(args, table, room, actor):
    """Keep transitions only at crossings of predicates relevant to the exit."""
    tests = demands(table, room)
    for obj, commands in histories(table, room, actor, args.limit):
        turns = observe(args, commands)
        state = table.initial.copy()
        for t, turn in enumerate(turns):
            changes = {k: v for k, _, v in model.deltas(turn)}
            if t > len(commands):
                if state["global:0"] != room or state[actor] != obj:
                    break
                enabled = {
                    k
                    for k, vs, pos in tests
                    if k in changes
                    and (changes[k] in vs) == pos
                    and (state[k] in vs) != pos
                }
                state.update(changes)
                if enabled and state["global:0"] == room:
                    effects = {k: v for k, v in state.items() if table.initial[k] != v}
                    yield location_plan.Arc(
                        0,
                        room,
                        {"effects": effects, "event": sorted(enabled)},
                        tuple(commands + ["wait"] * (t - len(commands))),
                        t,
                    )
            else:
                state.update(changes)

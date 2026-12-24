"""Recognize a discrete motion controller from a guarded exit and timer IR."""

from collections import ChainMap, defaultdict
from math import gcd

from tools import finite_plan, location_events, transitions


def paired_updates(rows):
    """Index selectors that control one of two counters advancing together."""
    modes = defaultdict(set)
    for row in rows:
        changes = row.get("deltas", {})
        if len(changes) != 2:
            continue
        for pos, step in changes.items():
            if step != 1:
                continue
            (velocity,) = changes.keys() - {pos}
            for key, values, positive in row["guards"]:
                if (
                    key not in changes
                    and positive
                    and isinstance(values, list)
                    and len(values) == 1
                ):
                    modes[pos, velocity, key].add((changes[velocity], values[0]))
    return modes


def motion(rows, callback):
    """Join opposite velocity increments to a shared unit counter and selector."""
    limits = defaultdict(set)
    for expr in callback["defs"].values():
        if expr["op"] == "eq_any":
            for key, value in transitions.comparisons(callback, expr):
                limits[key].add(value)
    for (pos, velocity, selector), choices in paired_updates(rows).items():
        if len(choices) != 2 or len(limits[pos]) != 1:
            continue
        (down, reverse), (up, forward) = sorted(choices)
        (distance,) = limits[pos]
        if down < 0 < up and forward != reverse:
            yield {
                "position": pos,
                "velocity": velocity,
                "selector": selector,
                "acceleration": up,
                "braking": -down,
                "distance": distance,
                "forward": forward,
                "reverse": reverse,
            }


def schedule(distance, acceleration, braking, commands):
    """Maximize peak velocity subject to a complete stop at the target counter."""
    forward, reverse, standby = commands
    unit = gcd(acceleration, braking)
    cycles, coast = divmod(distance, (acceleration + braking) // unit)
    if not cycles:
        raise ValueError("no stopped shuttle trajectory")
    up = cycles * braking // unit
    down = cycles * acceleration // unit
    return (
        [forward]
        + [standby] * (up - 1)
        + [reverse]
        + [standby] * coast
        + [reverse]
        + [standby] * (down - 1)
    )


def controls(arcs, spec, standby):
    """Resolve acceleration, neutral and braking through the registering handler."""
    key = spec["selector"]
    options = defaultdict(set)
    for arc in arcs:
        if key in arc.rule["effects"] and len(arc.commands) == 1:
            options[arc.rule["effects"][key]].add(arc.commands[0])
    up = options[spec["forward"]]
    down = options[spec["reverse"]] & options[0]
    if len(up) == len(down) == 1:
        return schedule(
            spec["distance"],
            spec["acceleration"],
            spec["braking"],
            (up.pop(), down.pop(), standby),
        )
    return None


def authorize(initial, local, trigger, test):
    """Require a local writer satisfying the trigger at the departure station."""
    guards = finite_plan.normalize(trigger.rule["guards"])
    for arc in local:
        rule = finite_plan.Relation(arc.rule)
        station = rule.guards.get(test[0])
        if not station or not finite_plan.matches(initial[test[0]], station):
            continue
        if not finite_plan.satisfies(guards, ChainMap(rule.effects, initial)):
            continue
        for key in guards.keys() & rule.effects.keys():
            if not finite_plan.matches(initial[key], guards[key]):
                yield arc, key


def arrival(rows, test, spec):
    """Demand a single simultaneous reset of motion and change of station."""
    for row in rows:
        effects = row["effects"]
        if (
            test[0] in effects
            and finite_plan.matches(effects[test[0]], test)
            and all(
                effects.get(spec[k]) == 0 for k in ("position", "velocity", "selector")
            )
        ):
            return {test[0]: effects[test[0]], spec["velocity"]: 0}
    return None


def recover(compiler, arcs, test, *, standby="wait"):
    """Infer a candidate stopped crossing from an unsatisfied station predicate."""
    if finite_plan.matches(compiler.initial[test[0]], test):
        return None
    for trigger, callback, writes in location_events.triggers(compiler):
        if test[0] not in writes:
            continue
        rows = [row for row in compiler.rules if row["routine"] == callback]
        local = [
            a for a in arcs if a.source == a.target == trigger.source and a.commands
        ]
        handler = [a for a in local if a.rule.get("routine") == trigger.rule["routine"]]
        for spec in motion(rows, compiler.index.functions[callback]):
            moves = controls(handler, spec, standby)
            if not moves or moves[0] not in trigger.commands:
                continue
            effects = arrival(rows, test, spec)
            if not effects:
                continue
            for arc, key in authorize(compiler.initial, local, trigger, test):
                return dict(
                    spec,
                    room=trigger.source,
                    callback=callback,
                    commands=[*arc.commands, *moves],
                    authorization=key,
                    guards=arc.rule["guards"],
                    effects=effects,
                )
    return None

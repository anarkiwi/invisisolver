"""Resolve missing exit guards from verified local prompt histories."""

from collections import defaultdict
import subprocess

from tools import finite, finite_plan, location_plan, model, panel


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


def registrations(index):
    """Join timer registrations to the enable store on the returned row."""
    for root, fn in index.functions.items():
        if not any(label.startswith("property:") for label in index.roots[root]):
            continue
        enabled = {
            e["args"][0].get("result")
            for e in fn["effects"]
            if e["op"] == "store_word" and e["args"][-1] == {"word": 1}
        }
        for e in fn["effects"]:
            if e["op"] != "call" or len(e["args"]) < 3 or e["pc"] not in enabled:
                continue
            callback = 2 * e["args"][1].get("word", 0)
            if any(
                label.startswith("callback:") for label in index.roots.get(callback, ())
            ):
                yield root, e["pc"], callback


def triggers(compiler):
    """Bind the registering command to its handler's owner and callback writes."""
    index = compiler.index
    writes = defaultdict(set)
    for row in compiler.rules:
        writes[row["routine"]].update(row["effects"])
    for root, pc, callback in registrations(index):
        fn = index.functions[root]
        guards, params, gaps, _ = finite.conditions(fn, pc, index.roles, index.fields)
        row = {
            "routine": root,
            "pc": pc,
            "guards": guards,
            "params": params,
            "gaps": gaps,
            "effects": {},
        }
        rule = finite_plan.Relation(row)
        if not rule.accepts() or not rule.params.get("action", (None, None, False))[2]:
            continue
        for arc in compiler.scoped(row, rule):
            if arc.commands:
                yield arc, callback, writes[callback]


def events(args, table, room, actor, scheduled=()):
    """Probe waits and relevant registering commands from concrete arrivals."""
    tests = demands(table, room)
    fields = {test[0] for test in tests}
    for obj, commands in histories(table, room, actor, args.limit):
        arrival = (room, actor, obj)
        for event, _ in crossings(args, table, arrival, commands, tests):
            yield event
        for arc, callback, writes in scheduled:
            if arc.source != room or not fields.intersection(writes):
                continue
            for event, changes in crossings(
                args, table, arrival, commands + list(arc.commands), tests
            ):
                if writes.intersection(event.rule["event"]):
                    yield completion(
                        (arc, callback, writes), event, changes, len(commands)
                    )


def completion(trigger, event, changes, start):
    """Limit a reusable room action to observed callback writes."""
    arc, callback, writes = trigger
    effects = {k: v for k, v in changes.items() if k in writes}
    row = dict(arc.rule, callback=callback, effects=effects, event=event.rule["event"])
    suffix = event.commands[start:]
    return location_plan.Arc(arc.source, arc.source, row, suffix, len(suffix))


def crossings(args, table, arrival, commands, tests):
    """Keep transitions only at crossings of predicates relevant to the exit."""
    room, actor, obj = arrival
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
                ), changes
        else:
            state.update(changes)

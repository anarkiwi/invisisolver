"""Infer guarded item deliveries by room handlers and recurring callbacks."""

from copy import copy

from tools import finite, finite_plan, location_events, location_ir, transitions


def prerequisite(compiler, row):
    """Locate the room-specific call to the helper setting a missing global."""
    index = compiler.index
    for test in row["guards"]:
        key = test[0]
        if not key.startswith("global:") or finite_plan.matches(
            compiler.initial[key], test
        ):
            continue
        writers = {
            index.sites[site][0]
            for site, arg in index.writers[key]
            if "word" in arg and finite_plan.matches(arg["word"], test)
        }
        for root, fn in index.functions.items():
            for e in fn["effects"]:
                if e["op"] != "call" or 2 * e["args"][0].get("word", 0) not in writers:
                    continue
                guards, _, _, _ = finite.conditions(
                    fn, e["pc"], index.roles, index.fields
                )
                for k, values, yes in guards:
                    if k == location_ir.HERE and yes and len(values) == 1:
                        return {
                            "room": values[0],
                            "test": test,
                            "caller": root,
                            "pc": e["pc"],
                        }
    return None


def observation(compiler, room, item, effects):
    """Bind a local output that branches on a property changed at delivery."""
    index = compiler.index
    keys = {k for k in effects if k.startswith(f"attribute:{item}:")}
    for root, fn in index.functions.items():
        owners = [
            int(s.split(":")[1]) for s in index.roots[root] if s.startswith("property:")
        ]
        if len(owners) != 1:
            continue
        for e in fn["effects"]:
            if e["op"] != "output":
                continue
            guards, params, _, _ = finite.conditions(
                fn, e["pc"], index.roles, index.fields
            )
            if [location_ir.HERE, [room], True] not in guards or not any(
                g[0] in keys for g in guards
            ):
                continue
            rule = finite_plan.Relation({"params": params})
            return inspect_command(
                compiler, rule, compiler.noun(rule, room, owners[0], root)
            )
    return None


def inspect_command(compiler, rule, name):
    """Prefer an unrestricted direct slot for a room-local object."""
    for action in location_ir.positive(rule, "action"):
        for template in compiler.templates[action]:
            text = template["template"]
            if name and text and "<direct>" in text and not template["syntax"][5]:
                return text.replace("<direct>", name)
    return None


def entrance(compiler, triggers, trigger):
    """Disambiguate an interlocked door against its neighbors on the outer side."""
    for gate, _, _ in trigger.rule["guards"]:
        if not gate.startswith("attribute:"):
            continue
        door = int(gate.split(":")[1])
        if door not in compiler.doors or trigger.source in compiler.doors[door]:
            continue
        for arc, callback, writes in triggers:
            if gate not in writes or not any(
                r["routine"] == callback and r["effects"].get(gate) == 0
                for r in compiler.rules
            ):
                continue
            peers = {
                d: arc.source
                for d, rooms in compiler.doors.items()
                if arc.source in rooms
            }
            if len(peers) < 2:
                continue
            local = copy(compiler)
            parents, *words = compiler.lexicon
            local.lexicon = (parents | peers, *words)
            cmd = local.render(finite_plan.Relation(arc.rule), arc.source, [door], [])
            if cmd:
                return {
                    "room": arc.source,
                    "command": cmd[0],
                    "field": gate,
                    "callback": callback,
                }
    return None


def safe(compiler, row):
    """Exclude intermediate calls and timer cancellation, allow a local move."""
    fn = compiler.index.functions[row["routine"]]
    sites = {e["pc"]: e for e in fn["effects"]}
    return all(
        pc in sites
        and sites[pc]["op"] == "move"
        and transitions.source(fn, sites[pc]["args"][1]) == location_ir.HERE
        for pc in row.get("gaps", ())
    )


def schedule(compiler, arcs, trigger, goal, observe):
    """Solve the door condition at each callback tick in counter order."""
    tests = finite_plan.Relation(goal).guards
    (clock,) = tests.keys() & goal["deltas"].keys()
    (door,) = tests.keys() - {clock}
    controls = {
        a.rule["effects"][door]: a.commands[0]
        for a in arcs
        if a.source == trigger.source
        and a.rule.get("routine") == trigger.rule["routine"]
        and door in a.rule["effects"]
        and a.commands
    }
    commands = list(trigger.commands)
    (current,) = (k for k, cmd in controls.items() if cmd == commands[0])
    for values in phases(compiler, goal, clock, door, controls):
        if current in values:
            commands.append(observe)
        else:
            (current,) = values
            commands.append(controls[current])
    return commands


def phases(compiler, goal, clock, door, controls):
    """Project safe local branches on the counter and the controlled bit."""
    (end,) = finite_plan.Relation(goal).guards[clock][1]
    step = goal["deltas"][clock]
    rows = [
        finite_plan.Relation(r).guards
        for r in compiler.rules
        if r["routine"] == goal["routine"] and (r == goal or safe(compiler, r))
    ]
    for tick in range(compiler.initial[clock] + step, end + 1, step):
        yield {
            value
            for value in controls
            for guards in rows
            if finite_plan.satisfies(guards, {clock: tick, door: value})
        }


def recover(compiler, arcs, item):
    """Recover a timed transfer anchored by the item's literal destination."""
    field = f"parent:{item}"
    for goal in compiler.rules:
        room = goal["effects"].get(field)
        if room not in compiler.rooms or not goal.get("deltas"):
            continue
        triggers = list(location_events.triggers(compiler))
        for trigger, callback, _ in triggers:
            if callback == goal["routine"] and trigger.source == room:
                return bind(compiler, arcs, item, goal, (trigger, triggers))
    return None


def bind(compiler, arcs, item, goal, registration):
    """Join the controller's readiness test to its room event producer."""
    trigger, triggers = registration
    room = trigger.source
    (actor,) = [
        int(k.split(":")[1])
        for k, v in goal["effects"].items()
        if k.startswith("parent:") and not v
    ]
    observe = observation(compiler, room, item, goal["effects"])
    pickup = next(
        a.commands[0]
        for a in arcs
        if a.source == room
        and a.rule.get("effects", {}).get(f"parent:{item}") == compiler.player
        and a.commands
    )
    row, test = readiness(compiler, trigger)
    if not row or not observe:
        return None
    return {
        "room": room,
        "actor": actor,
        "prerequisite": prerequisite(compiler, row),
        "ready": test,
        "guards": trigger.rule["guards"],
        "observe": observe,
        "entrance": entrance(compiler, triggers, trigger),
        "commands": schedule(compiler, arcs, trigger, goal, observe) + [pickup],
        "arrival": goal["effects"],
        "callback": goal["routine"],
    }


def readiness(compiler, trigger):
    """Identify a room handler that establishes a registration test."""
    for row in compiler.rules:
        if not any(
            s.startswith(f"property:{trigger.source}:")
            for s in compiler.index.roots.get(row["routine"], ())
        ):
            continue
        for test in trigger.rule["guards"]:
            value = row["effects"].get(test[0])
            if value is not None and finite_plan.matches(value, test):
                return row, test
    return None, None

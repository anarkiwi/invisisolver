"""Infer a remote tool's power source, alternate target and guarded disposal."""

from copy import copy

from tools import finite, finite_plan, location_events, location_ir, transitions


def release(compiler, device, installed):
    """Bind a generic handler moving the installed part to the current room."""
    index = compiler.index
    for site, arg in index.writers[installed]:
        root, e, _ = index.sites[site]
        fn = index.functions[root]
        if transitions.source(fn, arg) != location_ir.HERE:
            continue
        guards, params, _, _ = finite.conditions(fn, e["pc"], index.roles, index.fields)
        rule = finite_plan.Relation(
            {
                "guards": guards,
                "params": params,
                "actions": [
                    f["action"] for f in compiler.forms if f["routine"] == root
                ],
            }
        )
        if (
            location_ir.positive(rule, "direct") == [device]
            and installed in rule.guards
        ):
            return compiler.render(rule, compiler.tree.parent[device], [device], [])[0]
    return None


def power(compiler, arcs, root, device):
    """Find the mutually exclusive insert whose sibling is installed at boot."""
    for arc in arcs:
        if arc.rule.get("routine") != root or not arc.commands:
            continue
        for key, values, yes in arc.rule["guards"]:
            if (
                yes
                or values != [device]
                or not key.startswith("parent:")
                or compiler.initial[key] != device
            ):
                continue
            (part,) = location_ir.positive(finite_plan.Relation(arc.rule), "direct")
            if arc.rule["effects"].get(f"parent:{part}") != device:
                continue
            (room,) = compiler.homes(part)
            rule = finite_plan.Relation(arc.rule)
            (action,) = location_ir.positive(rule, "action")
            local = copy(compiler)
            local.templates = {action: compiler.templates[action][:1]}
            return {
                "battery": part,
                "room": room,
                "release": release(compiler, device, key),
                "insert": local.render(rule, room, [part], [device])[0],
                "installed": key,
            }
    return None


def emergence(compiler, operand, origin):
    """Find a room event moving the alternate operand into local scope."""
    index = compiler.index
    for site, arg in index.writers[f"parent:{operand}"]:
        root, effect, _ = index.sites[site]
        fn = index.functions[root]
        if transitions.source(fn, arg) != location_ir.HERE:
            continue
        for label in index.roots[root]:
            if not label.startswith("property:"):
                continue
            room = int(label.split(":")[1])
            if room in compiler.rooms and room != origin:
                guards, *_ = finite.conditions(
                    fn, effect["pc"], index.roles, index.fields
                )
                return room, guards, root
    return None


def disposal(compiler, arcs, origin, device, counters):
    """Join a heat-guarded removal to the event establishing its second operand."""
    key = f"parent:{device}"
    for arc in arcs:
        row = arc.rule
        if not arc.commands or row.get("effects", {}).get(key) != 0:
            continue
        for test in row["guards"]:
            if test[0] not in counters:
                continue
            for other, v in row["effects"].items():
                if other == key or v or not other.startswith("parent:"):
                    continue
                obj = int(other.split(":")[1])
                source = emergence(compiler, obj, origin)
                if source and arc.source == source[0]:
                    yield {
                        "destination": arc.source,
                        "operand": obj,
                        "heat": test,
                        "finish": arc.commands[0],
                        "effects": row["effects"],
                        "entry": source[1],
                        "handler": source[2],
                    }


def firing(compiler, root, device, finish):
    """Follow the alternate indirect argument to its guarded helper."""
    fn = compiler.index.functions[root]
    for e in fn["effects"]:
        if e["op"] != "call":
            continue
        _, params, _, _ = finite.conditions(
            fn, e["pc"], compiler.index.roles, compiler.index.fields
        )
        rule = finite_plan.Relation({"params": params})
        obj = finish["operand"]
        if location_ir.positive(rule, "indirect") == [obj]:
            command = compiler.render(rule, finish["destination"], [device], [obj])[0]
            return command, 2 * e["args"][0]["word"]
    return None


def latch(compiler, finish, helper):
    """Identify the event flag that the alternate target's timer consumes."""
    callbacks = {
        cb
        for owner, _, cb in location_events.registrations(compiler.index)
        if owner == finish["handler"]
    }
    helpers = [r for r in compiler.rules if r["routine"] == helper]
    for row in compiler.rules:
        if row["routine"] not in callbacks:
            continue
        for test in row["guards"]:
            key = test[0]
            if key not in row["effects"] or finite_plan.matches(
                row["effects"][key], test
            ):
                continue
            for writer in helpers:
                if key in writer["effects"] and finite_plan.matches(
                    writer["effects"][key], test
                ):
                    return test, writer
    raise ValueError("no guarded response to the alternate action")


def setting(arcs, helper):
    """Choose the largest accepted dial literal satisfying the alternate branch."""
    for test in helper["guards"]:
        choices = [
            (arc.rule["effects"][test[0]], arc.commands[0])
            for arc in arcs
            if arc.commands
            and test[0] in arc.rule["effects"]
            and location_ir.positive(finite_plan.Relation(arc.rule), "number")
            and finite_plan.matches(arc.rule["effects"][test[0]], test)
        ]
        if choices:
            return max(choices)[1]
    return None


def recover(compiler, arcs, report):
    """Trace a remote writer's handler to its coupled control actions."""
    site = report["remote"][0]
    (root,) = {r["routine"] for r in site["rows"] if r.get("helper")}
    (device,) = [
        int(s.split(":")[1])
        for s in compiler.index.roots[root]
        if s.startswith("property:")
    ]
    callbacks = {
        cb
        for a, cb, _ in location_events.triggers(compiler)
        if a.rule["routine"] == root
    }
    counters = {
        k
        for r in compiler.rules
        if r["routine"] in callbacks
        for k, v in r.get("deltas", {}).items()
        if v > 0
    }
    prefixes = list(disposal(compiler, arcs, site["room"], device, counters))
    (finish,) = [
        r
        for r in prefixes
        if all(p["effects"].items() <= r["effects"].items() for p in prefixes)
    ]
    fire, helper = firing(compiler, root, device, finish)
    test, writer = latch(compiler, finish, helper)
    return dict(
        finish,
        **power(compiler, arcs, root, device),
        device=device,
        fire=fire,
        setting=setting(arcs, writer),
        latch=test,
        helper=helper,
    )

"""Recover guarded exits controlled by object dispatch and indirect calls."""

from collections import defaultdict
from dataclasses import replace

from tools import finite_plan, location_ir, location_plan, victory_slice


def conditions(fn, pc):
    """Read the branch conjunction at a particular instruction."""
    return [victory_slice.predicate(fn, *g) for g in fn["guards"].get(str(pc), ())]


def roots(compiler):
    """Index handlers by receiver and dispatch property."""
    for owner, labels in compiler.index.roots.items():
        for label in labels:
            if label.startswith("property:"):
                _, obj, prop = label.split(":")
                yield int(obj), int(prop), owner


def setters(compiler):
    """Match an open/close helper testing the same attribute it writes."""
    for owner, fn in compiler.index.functions.items():
        for effect in fn["effects"]:
            if effect["op"] != "set_attribute" or effect["args"][0] != {"input": 0}:
                continue
            bit = effect["args"][1].get("word")
            tests = conditions(fn, effect["pc"])
            if (f"attribute:*:{bit}", [0], True) in tests:
                for key, values, yes in tests:
                    if compiler.roles.get(key) == "action" and yes:
                        yield from ((owner, (bit, action)) for action in values)


def door_calls(compiler):
    """Pair specialized parser calls with matching generic attribute assignments."""
    helpers = dict(setters(compiler))
    for obj, _, owner in roots(compiler):
        if obj not in compiler.doors:
            continue
        fn = compiler.index.functions[owner]
        for call in fn["effects"]:
            if call["op"] != "call" or len(call["args"]) < 2:
                continue
            target, operand = call["args"][:2]
            role = compiler.roles.get(f"global:{operand.get('global',{}).get('slot')}")
            if operand.get("word") != obj and role != "direct":
                continue
            helper = target.get("word", 0) * 2
            if helper in helpers:
                bit, action = helpers[helper]
                tests = conditions(fn, call["pc"])
                yield obj, bit, action, [
                    t
                    for t in tests
                    if t[0] in compiler.initial and t[0] not in compiler.roles
                ]


def reveals(compiler, arcs, obj, room):
    """Collect enabling assignments co-written with removal of a hidden flag."""
    for trigger in arcs:
        if (
            trigger.source == room
            and trigger.target == room
            and any(
                k.startswith(f"attribute:{obj}:") and v == 0 and compiler.initial[k]
                for k, v in trigger.rule.get("effects", {}).items()
            )
        ):
            yield from (
                (k, [v], True)
                for k, v in trigger.rule["effects"].items()
                if k.startswith("global:") and compiler.initial[k] != v
            )


def doors(compiler, arcs):
    """Ground each guarded helper at all exit sites that read its result."""
    for obj, bit, action, tests in door_calls(compiler):
        key = f"attribute:{obj}:{bit}"
        rooms = {
            a.source
            for a in arcs
            if a.source != a.target
            and any(k == key for k, _, _ in a.rule.get("guards", ()))
        }
        models = [
            a
            for a in arcs
            if a.rule.get("effects", {}).get(key) == 1
            and action in a.rule.get("actions", ())
        ]
        if not models:
            continue
        arc = models[0]
        arcs[:] = [a for a in arcs if a not in models]
        _, nouns, adj = compiler.lexicon
        for room in sorted(rooms | {a.source for a in models}):
            if not finite_plan.satisfies(
                finite_plan.normalize(t for t in tests if t[0] == location_ir.HERE),
                {location_ir.HERE: room},
            ):
                continue
            guards = [test for test in arc.rule["guards"] if test[0] != compiler.actor]
            guards.extend([*tests, (compiler.actor, [room], True)])
            guards.extend(reveals(compiler, arcs, obj, room))
            commands = arc.commands
            if adj.get(obj) and nouns.get(obj) and room not in compiler.doors[obj]:
                commands = (f"{commands[0].split()[0]} {adj[obj][0]} {nouns[obj][0]}",)
            arcs.append(
                replace(
                    arc,
                    source=room,
                    target=room,
                    commands=commands,
                    rule=dict(arc.rule, guards=guards),
                )
            )


def notifications(functions, owner):
    """Find property invocations following removal of the receiver."""
    removed = False
    fn = functions[owner]
    for op in sorted(fn["effects"], key=lambda e: e["pc"]):
        if op["op"] != "call" or len(op["args"]) != 2:
            continue
        target, arg = op["args"]
        if arg == {"input": 0}:
            callee = functions.get(target.get("word", 0) * 2, {})
            removed = any(
                e["op"] == "remove" and e["args"] == [{"input": 0}]
                for e in callee.get("effects", ())
            )
        expr = fn["defs"].get(str(target.get("ref")), {})
        if (
            removed
            and expr.get("op") == "property"
            and expr["args"][0] == {"input": 0}
            and "word" in arg
        ):
            yield expr["args"][1].get("word"), arg["word"]
            return


def functions_for(compiler, root):
    """Follow literal calls with the parser's direct object as receiver."""
    functions = compiler.index.functions
    for effect in functions[root]["effects"]:
        if effect["op"] != "call":
            continue
        target = effect["args"][0].get("word", 0) * 2
        fn = functions.get(target, {})
        if not any(e["op"] == "random" for e in fn.get("effects", ())):
            continue
        for op in fn["effects"]:
            if op["op"] != "call" or len(op["args"]) < 2:
                continue
            arg = op["args"][1].get("global", {}).get("slot")
            callee = op["args"][0].get("word", 0) * 2
            if compiler.roles.get(f"global:{arg}") == "direct" and callee in functions:
                yield from notifications(functions, callee)


def eliminations(compiler):
    """Bind randomized binary actions to their completion notifications."""
    dispatch = defaultdict(list)
    for obj, prop, owner in roots(compiler):
        dispatch[prop].append((obj, owner))
    for form in compiler.forms:
        if form["arity"] != 2 or form["routine"] not in compiler.index.functions:
            continue
        for prop, mode in functions_for(compiler, form["routine"]):
            for obj, owner in dispatch[prop]:
                if compiler.initial[f"parent:{obj}"] in compiler.rooms:
                    yield form, mode, obj, owner


def combat(compiler, arcs):
    """Require a compatible instrument and observe the receiver leaving play."""
    for form, mode, obj, owner in eliminations(compiler):
        fn = compiler.index.functions[owner]
        room = compiler.initial[f"parent:{obj}"]
        effects = {f"parent:{obj}": 0}
        for r in compiler.rules:
            if r["routine"] == owner and ("input:0", [mode], True) in conditions(
                fn, r["pc"]
            ):
                effects.update(r["effects"])
        keys = {
            k
            for a in arcs
            if a.source == room and a.target != room
            for k, _, _ in a.rule.get("guards", ())
        }
        if keys.intersection(effects):
            random = {e["pc"] for e in fn["effects"] if e["op"] == "random"}
            arcs[:] = [
                a
                for a in arcs
                if not (
                    a.rule.get("routine") == owner
                    and random.intersection(a.rule.get("gaps", ()))
                    and keys.intersection(a.rule.get("effects", {}))
                )
            ]
            yield from weapons(compiler, form, obj, room, effects)


def weapons(compiler, form, obj, room, effects):
    """Specialize grammar attribute constraints against the boot objects."""
    rule = finite_plan.Relation({"actions": [form["action"]]})
    for template in form["templates"]:
        direct, indirect = template["syntax"][3:5]
        if not compiler.initial.get(f"attribute:{obj}:{direct}"):
            continue
        for item in compiler.lexicon[1]:
            if not compiler.initial.get(f"attribute:{item}:{indirect}"):
                continue
            cmd = compiler.render(rule, room, [obj], [item])
            if cmd:
                row = {
                    "effects": effects,
                    "guards": [
                        (f"parent:{item}", [compiler.player], True),
                        (f"parent:{obj}", [room], True),
                    ],
                    "completion": {f"parent:{obj}": 0},
                    "standby": cmd[0],
                    "before": {f"parent:{obj}": room},
                }
                yield location_plan.Arc(room, room, row, cmd)
        break


def closures(compiler, arcs):
    """Apply arrival handlers that close a door used on the same edge."""
    for room, _, owner in roots(compiler):
        if room not in compiler.rooms:
            continue
        fn = compiler.index.functions[owner]
        for effect in fn["effects"]:
            if effect["op"] != "clear_attribute" or not all(
                "word" in arg for arg in effect["args"]
            ):
                continue
            obj, bit = [arg["word"] for arg in effect["args"]]
            key = f"attribute:{obj}:{bit}"
            tests = conditions(fn, effect["pc"])
            if (
                not any(k == "input:0" and p for k, _, p in tests)
                or (key, [1], True) not in tests
            ):
                continue
            for i, arc in enumerate(arcs):
                if (
                    arc.target == room
                    and arc.source != room
                    and any(
                        k == key and p and vs == [1]
                        for k, vs, p in arc.rule.get("guards", ())
                    )
                ):
                    row = dict(arc.rule, effects=arc.rule["effects"] | {key: 0})
                    arcs[i] = replace(arc, rule=row)

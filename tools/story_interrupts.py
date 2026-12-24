"""Project nested parser loops and inventory-dependent arrival redirects."""

from dataclasses import replace

from tools import location_ir, story_barriers, victory_slice, zil


def protection(compiler, fn, room):
    """A return on local possession bypasses a room's involuntary movement."""
    for expr in fn["defs"].values():
        args = expr["args"]
        if expr["op"] != "eq_any" or len(args) != 3:
            continue
        test = fn["tests"].get(str(expr["pc"]), {})
        if not test.get("nonzero") or "return" not in test.get("taken", {}):
            continue
        fields = {f"global:{a.get('global',{}).get('slot')}" for a in args[1:]}
        if location_ir.HERE not in fields or not any(
            compiler.roles.get(k) == "actor" for k in fields
        ):
            continue
        parent = fn["defs"].get(str(args[0].get("ref")), {})
        if parent.get("op") == "parent" and "word" in parent["args"][0]:
            yield f"parent:{parent['args'][0]['word']}", [compiler.player, room], True


def vocabulary(data):
    """Recover aligned dictionary entries from the V3 header."""
    offset = zil.word(data, 8)
    header = offset + 1 + data[offset]
    width = data[header]
    first = header + 3
    return range(first, first + width * zil.word(data, header + 1), width)


def answer(fn, pc, data):
    """Resolve a literal word comparison that enables a local input-loop exit."""
    for guard in reversed(fn["guards"].get(str(pc), ())):
        key, values, positive = victory_slice.predicate(fn, *guard)
        if (
            key is None
            and positive
            and len(values) == 1
            and values[0] in vocabulary(data)
        ):
            return zil.spelling(data, values[0])
    return None


def interrupts(fn, data):
    """Match nested reads to their guarded deactivation stores."""
    for event in fn["effects"]:
        if event["op"] != "input_line":
            continue
        for key, values, yes in story_barriers.conditions(fn, event["pc"]):
            if not key or not key.startswith("global:") or values != [0] or not yes:
                continue
            for effect in fn["effects"]:
                if effect["op"] == {"store_global": int(key.split(":")[1])} and effect[
                    "args"
                ] == [{"word": 1}]:
                    if word := answer(fn, effect["pc"], data):
                        yield key, word


def expand(compiler, arcs, data):
    """Compose first-arrival side effects with the edge delivering the actor."""
    for room, _, owner in story_barriers.roots(compiler):
        if room not in compiler.rooms:
            continue
        fn = compiler.index.functions[owner]
        guards = list(protection(compiler, fn, room))
        nested = dict(interrupts(fn, data))
        if not guards and not nested:
            continue
        for i, arc in enumerate(arcs):
            if arc.target != room or arc.source == room:
                continue
            rule = dict(arc.rule, guards=[*arc.rule.get("guards", ()), *guards])
            if nested:
                rule["interrupts"] = nested
                rule["effects"] = rule["effects"] | dict.fromkeys(nested, 1)
            arcs[i] = replace(arc, rule=rule)

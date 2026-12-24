"""Recover player-relative moves and visibility requirements from actor dispatch."""

from collections import defaultdict
from dataclasses import replace

from tools import (
    finite,
    finite_grammar,
    finite_plan,
    location_ir,
    location_plan,
    transitions,
    victory_slice,
)


def helpers(compiler):
    """Require the same input to update both the actor parent and HERE."""
    pairs = finite_grammar.motion_pairs(
        compiler.index.functions, compiler.roles, {compiler.player}
    )
    return {pair.root: pair for pair in pairs if pair.room == location_ir.HERE}


def movement(compiler, ir):
    """Specialize a literal room argument at the call and its enclosing handler."""
    index = compiler.index
    pairs = helpers(compiler)
    for root, fn in index.functions.items():
        for pc, pair, dest in finite_grammar.literal_moves(fn, pairs, ir["objects"]):
            if dest not in compiler.rooms:
                continue
            path = dict(finite.dominators(fn))[pc]
            spec = {"routine": root, "pc": pc, "actions": [], "extra": ()}
            row = finite.prefix(fn, spec, path[:-1], compiler.roles, index.fields)
            row["effects"].update({compiler.actor: dest, pair.room: dest})
            row["sites"] = [[root, pc], [pair.root, pair.move], [pair.root, pair.store]]
            yield row


def acquisitions(compiler, items):
    """Bind a literal item moved to the current actor, retaining prior removals."""
    index = compiler.index
    for item in items:
        for site, value in index.writers[f"parent:{item}"]:
            slot = value.get("global", {}).get("slot")
            if compiler.roles.get(f"global:{slot}") != "actor":
                continue
            root, effect, _ = index.sites[site]
            fn = index.functions[root]
            pc = effect["pc"]
            path = dict(finite.dominators(fn))[pc]
            spec = {"routine": root, "pc": pc, "actions": [], "extra": ()}
            row = finite.prefix(fn, spec, path[:-1], compiler.roles, index.fields)
            row["effects"][f"parent:{item}"] = compiler.player
            yield row


def dispatch(compiler, row):
    """A property handler needs a parser form naming its receiver."""
    rule = finite_plan.Relation(row)
    actions = location_ir.positive(rule, "action")
    if not actions or not rule.accepts():
        return
    rooms, direct, indirect = compiler.local(row, rule)
    if len(direct) != 1 or indirect:
        return
    obj = direct[0]
    for room in rooms:
        noun = compiler.noun(rule, room, obj, row["routine"])
        if not noun or room not in compiler.homes(obj):
            continue
        forms = [
            entry["template"]
            for a in actions
            for entry in compiler.templates[a]
            if entry["template"]
            and "<direct>" in entry["template"]
            and "<indirect>" not in entry["template"]
        ]
        if not forms:
            continue
        cmd = min(forms, key=lambda s: (len(s.split()), len(s), s)).replace(
            "<direct>", noun
        )
        if arc := compiler.bind(row, room, (cmd,)):
            arc.rule["guards"].append([compiler.actor, [room], True])
            if obj not in compiler.doors:
                arc.rule["guards"].append([f"access:{obj}", [room], True])
            yield arc


def arcs(compiler, ir, existing, goal):
    """Join movement and acquisition summaries with their active parser bindings."""
    items = set(goal.get("budget", {}).get("items", ()))
    for gate in goal.get("gates", ()):
        items.update(gate["equipment"])
    rows = [*movement(compiler, ir), *acquisitions(compiler, sorted(items))]
    rows.extend(location_ir.helper_rules(compiler.index, rows.copy()))
    known = {
        (
            a.source,
            a.target,
            a.commands,
            tuple(sorted(a.rule.get("effects", {}).items())),
        )
        for a in existing
    }
    for row in rows:
        if row.get("gaps") and location_ir.HERE in row["effects"]:
            continue
        for arc in dispatch(compiler, row):
            if (
                arc.source,
                arc.target,
                arc.commands,
                tuple(sorted(row["effects"].items())),
            ) not in known:
                yield arc


def scan_bits(fn, roles):
    """Find an attribute simultaneously tested on the room and scanned on the actor."""
    scans = defaultdict(set)
    for call in fn["effects"]:
        if call["op"] == "call" and len(call["args"]) >= 2:
            callee, obj, *_ = call["args"]
            slot = obj.get("global", {}).get("slot")
            if obj == {"input": 0} or roles.get(f"global:{slot}") == "actor":
                scans[callee.get("word")].add("input" in obj)
    if not any(len(group) == 2 for group in scans.values()):
        return
    stored = {
        e["args"][0].get("word") for e in fn["effects"] if isinstance(e["op"], dict)
    }
    for expr in fn["defs"].values():
        if expr["op"] == "attribute" and expr["args"][0] == {"input": 0}:
            bit = expr["args"][1].get("word")
            if bit is not None and bit in stored:
                yield bit


def risk_bits(compiler):
    """Trace the failed room predicate controlling random movement hazards."""
    for owner in helpers(compiler):
        fn = compiler.index.functions[owner]
        calls = {
            e["pc"]: e["args"][0].get("word", 0) * 2
            for e in fn["effects"]
            if e["op"] == "call"
            and len(e["args"]) == 2
            and transitions.source(fn, e["args"][1]) == location_ir.HERE
        }
        failed = {
            field
            for e in fn["effects"]
            if e["op"] == "random"
            for guard in fn["guards"].get(str(e["pc"]), ())
            for field, values, yes in [victory_slice.predicate(fn, *guard)]
            if field and yes and values == [0]
        }
        for e in fn["effects"]:
            if (
                e["pc"] in calls
                and transitions.location(e) in failed
                and e["args"] == [{"result": e["pc"]}]
            ):
                if scan := compiler.index.functions.get(calls[e["pc"]]):
                    yield from scan_bits(scan, compiler.roles)


def illuminated(compiler, ir, existing):
    """Split movement to dark rooms over available local or carried light sources."""
    bits = set(risk_bits(compiler))
    if len(bits) != 1:
        yield from existing
        return
    bit = bits.pop()
    sources = {key for key, v in compiler.initial.items() if v == 1}
    sources.update(
        key
        for arc in existing
        for key, v in arc.rule.get("effects", {}).items()
        if v == 1
    )
    objects = sorted(
        int(n)
        for n in ir["objects"]
        if int(n) not in compiler.rooms and f"attribute:{n}:{bit}" in sources
    )
    for arc in existing:
        field = f"attribute:{arc.target}:{bit}"
        if not arc.source or arc.target == arc.source or compiler.initial.get(field):
            yield arc
            continue
        guards = list(arc.rule.get("guards", ()))
        if field in sources:
            yield replace(
                arc, rule=dict(arc.rule, guards=[*guards, [field, [1], True]])
            )
        for obj in objects:
            tests = [
                [f"attribute:{obj}:{bit}", [1], True],
                [f"parent:{obj}", [compiler.player, arc.target], True],
            ]
            yield replace(arc, rule=dict(arc.rule, guards=guards + tests))


def shortcuts(compiler, ir):
    """Bind room-guarded, single-destination grammar actions without objects."""
    groups = defaultdict(list)
    for row in movement(compiler, ir):
        groups[row["routine"]].append(row)
    for form in ir["grammar"]["forms"]:
        rows = groups.get(form["routine"], ())
        if form["arity"] or len(rows) != 1 or rows[0]["gaps"]:
            continue
        row = rows[0]
        rooms = {
            r
            for k, values, include in row["guards"]
            if include and k == location_ir.HERE
            for r in values
        }
        commands = [
            entry["template"] for entry in form["templates"] if entry["template"]
        ]
        for room in rooms:
            if commands and room in compiler.rooms:
                yield location_plan.Arc(
                    room,
                    row["effects"][location_ir.HERE],
                    row,
                    (min(commands, key=len),),
                )

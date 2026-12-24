"""Regress literal actor transfers through co-located grammar handlers."""

from tools import finite_plan, location_ir, producers


def transfers(compiler, field):
    """Select handlers moving their direct argument from a guarded parent."""
    for row in compiler.rules:
        if row["effects"].get(field) != compiler.player:
            continue
        rule = finite_plan.Relation(row)
        if not rule.accepts() or field not in rule.guards:
            continue
        if location_ir.positive(rule, "direct") != [int(field.split(":")[1])]:
            continue
        for label in compiler.index.roots.get(row["routine"], ()):
            if label.startswith("property:"):
                yield int(label.split(":")[1]), row


def join(setup, transfer):
    """Discharge established tests and regress unaffected predicates jointly."""
    rule = finite_plan.Relation(transfer)
    writes = setup["effects"]
    dependencies = writes.keys() & rule.guards.keys()
    if len(dependencies) != 1 or setup.get("deltas", {}).keys() & rule.guards.keys():
        return None
    if not all(finite_plan.matches(writes[k], rule.guards[k]) for k in dependencies):
        return None
    guards = setup["guards"] + [g for g in transfer["guards"] if g[0] not in writes]
    if any(
        positive and not vs
        for _, vs, positive in finite_plan.normalize(guards).values()
    ):
        return None
    return dependencies.pop(), guards


def candidates(compiler, field):
    """Require a shared actor, room anchor and two renderable actions."""
    for actor, transfer in transfers(compiler, field):
        for setup in compiler.rules:
            if actor not in setup.get("present", ()):
                continue
            joined = join(setup, transfer)
            if joined is None:
                continue
            rule = finite_plan.Relation(setup)
            if not rule.accepts():
                continue
            rooms, _, _ = compiler.local(setup, rule)
            for room in rooms:
                if record := render(
                    compiler, (actor, room, field), setup, transfer, joined
                ):
                    yield record


def render(compiler, binding, setup, transfer, joined):
    """Bind the grammar action and address the receiving object's handler."""
    actor, room, field = binding

    noun = producers.object_phrase(compiler.lexicon, actor, compiler.player, room)
    commands = []
    for row in (setup, transfer):
        rule = finite_plan.Relation(row)
        action = compiler.render(
            rule,
            room,
            location_ir.positive(rule, "direct"),
            location_ir.positive(rule, "indirect"),
        )
        if not noun or len(action) != 1:
            return None
        commands.append(action[0])
    commands[1] = f"{noun}, {commands[1]}"
    presence = [f"parent:{actor}", [room], True]
    return {
        "actor": actor,
        "room": room,
        "field": field,
        "value": compiler.player,
        "commands": commands,
        "dependency": joined[0],
        "guards": joined[1] + [presence],
        "routines": [setup["routine"], transfer["routine"]],
        "step_guards": [row["guards"] + [presence] for row in (setup, transfer)],
    }


def recover(compiler, field):
    """Return one unambiguous actor-mediated acquisition or no binding."""
    if not field.startswith("parent:"):
        return None
    result = None
    for candidate in candidates(compiler, field):
        if result is not None and candidate != result:
            return None
        result = candidate
    return result

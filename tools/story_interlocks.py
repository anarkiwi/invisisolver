"""Preserve destructive effects across an input-triggered room callback."""

from dataclasses import replace

from tools import finite_plan, location_ir, story_effects


def objects(arc, role):
    """Resolve positive parser bindings of the requested operand."""
    return location_ir.positive(finite_plan.Relation(arc.rule), role)


def supplies(arc, tests):
    """Detect a guard established by this action."""
    effects = arc.rule.get("effects", {})
    return any(
        k in effects and finite_plan.matches(effects[k], test)
        for test in tests
        for k in [test[0]]
    )


def repairs(arcs, key):
    """Join a binary restorer to a matching tool activation."""
    for arc in arcs:
        if not arc.commands or arc.rule.get("effects", {}).get(key) != 1:
            continue
        for item in objects(arc, "indirect"):
            tests = [
                test
                for test in arc.rule["guards"]
                if test[0].startswith(f"attribute:{item}:")
            ]
            for use in arcs:
                if (
                    use.commands
                    and objects(use, "direct") == [item]
                    and supplies(use, tests)
                ):
                    yield item, use, arc


def conflicts(group, callback):
    """Find a trigger that invalidates another guard of its own callback."""
    guards = callback.rule["guards"]
    for trigger in group:
        if trigger == callback or not supplies(trigger, guards):
            continue
        for test in guards:
            key = test[0]
            if (
                key.startswith("attribute:")
                and trigger.rule["effects"].get(key) == 0
                and not finite_plan.matches(0, test)
            ):
                yield trigger, key


def restoration(compiler, arcs, trigger, key):
    """Reacquire objects moved to HERE before repairing their lost attribute."""
    obj = int(key.split(":")[1])
    fn = compiler.index.functions[trigger.rule["routine"]]
    if not any(
        e["op"] == "move"
        and e["args"][0] == {"word": obj}
        and e["args"][1].get("global", {}).get("slot") == 0
        and e["pc"] in trigger.rule["gaps"]
        for e in fn["effects"]
    ):
        return
    pickup = next(
        (
            a
            for a in arcs
            if compiler.take.intersection(a.rule.get("actions", ()))
            and a.commands
            and a.rule["effects"].get(f"parent:{obj}") == compiler.player
        ),
        None,
    )
    if pickup:
        for tool, use, fix in repairs(arcs, key):
            yield [tool, obj], pickup.commands + use.commands + fix.commands


def expand(compiler, ir, arcs):
    """Reserve every operand before the first destructive action."""
    waits = (story_effects.standby(ir["grammar"]),)
    for callback in list(arcs):

        if not callback.rule.get("routine") or callback.commands != waits:
            continue
        group = [
            a
            for a in arcs
            if a.commands
            and a.source == callback.source
            and a.rule.get("routine") == callback.rule["routine"]
        ]
        for trigger, key in conflicts(group, callback):
            repair = next(restoration(compiler, arcs, trigger, key), None)
            if not repair:
                continue
            items, commands = repair
            for consumer in group:
                if not supplies(callback, consumer.rule["guards"]):
                    continue
                operands = (
                    items + objects(trigger, "direct") + objects(consumer, "direct")
                )
                guards = [
                    (f"parent:{obj}", [compiler.player], True) for obj in operands
                ]
                rule = dict(
                    consumer.rule,
                    reserve=guards,
                    guards=[*trigger.rule["guards"], *guards],
                )
                arcs.remove(consumer)
                arcs.append(
                    replace(
                        consumer,
                        rule=rule,
                        commands=trigger.commands + commands + consumer.commands,
                    )
                )

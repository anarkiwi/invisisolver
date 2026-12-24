"""Find carried tools that change an exit remotely through a literal helper."""

from collections import defaultdict

from tools import finite, finite_plan, joint_plan, location_ir


def calls(index, helpers):
    """Select object handlers calling a writer with a literal indirect operand."""
    for root, fn in index.functions.items():
        objects = {
            int(r.split(":")[1]) for r in index.roots[root] if r.startswith("property:")
        }
        if len(objects) != 1:
            continue
        for effect in fn["effects"]:
            if effect["op"] != "call" or len(effect["args"]) != 1:
                continue
            dest = 2 * effect["args"][0].get("word", 0)
            if dest in helpers:
                yield root, min(objects), effect["pc"], dest


def bind(compiler, call):
    """Place a binary action at the target when the handler requires possession."""
    root, obj, pc, dest = call
    index = compiler.index
    guards, params, gaps, _ = finite.conditions(
        index.functions[root], pc, index.roles, index.fields
    )
    rule = finite_plan.Relation({"guards": guards, "params": params})
    indirect = location_ir.positive(rule, "indirect")
    if (
        len(indirect) != 1
        or (f"parent:{obj}", frozenset([compiler.player]), True)
        not in rule.guards.values()
    ):
        return
    for room in sorted(compiler.homes(indirect[0])):
        commands = compiler.render(rule, room, [obj], indirect, root)
        if commands:
            yield room, {
                "commands": commands,
                "routine": root,
                "helper": dest,
                "guards": guards,
                "gaps": gaps,
                "pc": pc,
            }


def recover(compiler, arcs, test):
    """Regress remote writes through previous helper outcomes and tool settings."""
    helpers = defaultdict(list)
    for row in compiler.rules:
        if compiler.index.roots.get(row["routine"]) == [] and not row.get("params"):
            helpers[row["routine"]].append(row)
    owners = {
        root
        for root, rows in helpers.items()
        if any(
            test[0] in r["effects"] and finite_plan.matches(r["effects"][test[0]], test)
            for r in rows
        )
    }
    for call in calls(compiler.index, owners):
        for room, action in bind(compiler, call):
            rows = [
                dict(
                    action,
                    guards=action["guards"] + row["guards"],
                    effects=row["effects"],
                    gaps=action["gaps"] + row.get("gaps", []),
                )
                for row in helpers[action["helper"]]
            ]
            rows.extend(
                dict(a.rule, commands=a.commands)
                for a in arcs
                if a.commands
                and location_ir.positive(finite_plan.Relation(a.rule), "number")
            )
            yield {
                "room": room,
                "test": test,
                "rows": list(joint_plan.relevance(rows, [test])),
            }

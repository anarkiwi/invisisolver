"""Recover actor inventory tests that guard a commanded door crossing."""

import z3

from tools import action_sites, symbolic, victory_slice


def required(compiler, root, slot):
    """Prove the called predicate equivalent to the candidate custody conjunction."""
    fn = compiler.functions[str(root)]
    items = {
        expr["args"][0]["word"]
        for expr in fn["defs"].values()
        if expr["op"] == "inside"
        and "word" in expr["args"][0]
        and expr["args"][1].get("global", {}).get("slot") == slot
    }
    if not items or fn["effects"]:
        return set()
    summary = compiler.summary(root, 0)
    actor = compiler.memory.read(symbolic.ENTRY, f"global:{slot}")
    custody = z3.And(
        *(compiler.memory.read(symbolic.ENTRY, f"parent:{i}") == actor for i in items)
    )
    solver = z3.Solver()
    solver.add(
        z3.Or(summary.gap, z3.Not(summary.live), z3.Xor(summary.result != 0, custody))
    )
    return items if solver.check() == z3.unsat else set()


def predicates(fn, move):
    """Locate nonzero results of direct calls controlling a movement site."""
    calls = {
        f"result:{e['pc']}": 2 * e["args"][0]["word"]
        for e in fn["effects"]
        if e["op"] == "call" and "word" in e["args"][0]
    }
    for guard in move["guards"]:
        key, values, positive = victory_slice.predicate(fn, guard["pc"], guard["truth"])
        if key in calls and values == [0] and not positive:
            yield calls[key]


def gates(ir, fields, routes, state):
    """Bind an inventory-gated transfer to its tested action and door."""
    functions, _, roles = action_sites.handler_index(ir)
    actors = [k for k, v in roles.items() if v == "actor"]
    if len(actors) != 1:
        return
    (actor,) = actors
    parser = victory_slice.parser_roles(functions, roles)
    compiler = symbolic.Compiler({"fields": fields, "functions": ir["functions"]})
    for move in routes["edges"]:
        if move["kind"] != "callback":
            continue
        for root in predicates(functions[move["owner"]], move):
            if root not in functions or not (items := required(compiler, root, actor)):
                continue
            if cmd := next(commands(ir, routes, parser, move), None):
                yield {
                    "source": move["object"],
                    "target": move["to"],
                    "command": cmd,
                    "equipment": sorted(items),
                    "player": state[f"global:{actor}"],
                    "predicate": root,
                }


def commands(ir, routes, parser, move):
    """Resolve a unary action by matching the transfer to the directed door edge."""
    doors = {
        e["door"]
        for e in routes["edges"]
        if e.get("door") and e["object"] == move["object"] and e["to"] == move["to"]
    }
    actions = {
        v
        for test in move["guards"]
        if parser.get(test.get("field")) == "action"
        and test["op"] == "eq_any"
        and test["truth"]
        for v in test["values"]
    }
    for form in ir["grammar"]["forms"]:
        if form["action"] in actions and form["arity"] == 1:
            for row in form["templates"]:
                template = row["template"]
                if template and "<direct>" in template:
                    for obj in sorted(doors):
                        yield template.replace("<direct>", ir["objects"][str(obj)])

"""Recognize recursive property sums compared with a computed capacity."""

from dataclasses import dataclass
from operator import add, mul, sub

import z3


@dataclass(frozen=True)
class Limit:
    """Capacity expression and the inventory weights at the first prompt."""

    holder: int
    maximum: int
    weights: tuple
    attribute: int
    multiplier: int
    period: int | None = None


def _property(memory, ir, item, field):
    for obj in ir["objects"]:
        if obj["id"] == item:
            for p in obj["properties"]:
                if p["id"] == field:
                    return int.from_bytes(
                        memory[p["address"] : p["address"] + len(p["data"])], "big"
                    )
    address = ir["initial_memory"]["objects"] + 2 * (field - 1)
    return int.from_bytes(memory[address : address + 2], "big")


def _result(group):
    return group[0].get("result") if len(group) == 1 else None


def _constant(group):
    return group[0].get("constant") if len(group) == 1 else None


def _expression(ops, group, lookup):
    if (constant := _constant(group)) is not None:
        return constant
    ins = ops.get(_result(group), {})
    args = ins.get("origins", [])
    if ins.get("op") == "get_prop":
        return lookup(*map(_constant, args))
    if ins.get("op") in ("sub", "add", "mul"):
        values = [_expression(ops, a, lookup) for a in args]
        if None not in values:
            return {"sub": sub, "mul": mul, "add": add}[ins["op"]](*values)
    return None


def _sums(ir):
    for body in ir["routines"]:
        code = body["instructions"]
        if not any(
            body["id"] in (i.get("call", {}).get("targets") or ()) for i in code
        ):
            continue
        if not {"get_child", "get_sibling", "add"}.issubset(i["op"] for i in code):
            continue
        for i in code:
            if i["op"] == "get_prop" and i["operands"][0] == {"variable": 1}:
                yield body["id"], i["operands"][1].get("small")


def _capacity(ops, sums):
    for i in ops.values():
        if i["op"] != "jg" or not i.get("origins"):
            continue
        left, right = i["origins"]
        total = ops.get(_result(left), {})
        if total.get("op") != "add":
            continue
        calls = [
            ops.get(_result(a), {}).get("call", {}).get("targets")
            for a in total["origins"]
        ]
        if calls[0] and calls[0] == calls[1] and calls[0][0] in sums:
            yield sums[calls[0][0]], right


def recover_limit(ir, memory, actor):
    """Evaluate the ceiling and its slope in the actor's numeric property."""
    ops = {i["pc"]: i for r in ir["routines"] for i in r["instructions"]}
    attrs = set()

    def read(item, prop):
        if item != actor or not prop:
            return None
        attrs.add(prop)
        return _property(memory, ir, item, prop)

    for field, expr in _capacity(ops, dict(_sums(ir))):
        attrs.clear()
        full = _expression(ops, expr, read)
        if full and len(attrs) == 1 and field:
            unit = _expression(ops, expr, lambda a, b: read(a, b) + 1) - full
            start = _property(memory, ir, actor, field)
            weights = tuple(
                (o["id"], _property(memory, ir, o["id"], field)) for o in ir["objects"]
            )
            attr = attrs.pop()
            return Limit(
                actor, full - start, weights, attr, unit, _period(ops, actor, attr)
            )
    return None


def unload(world, plan, index, maximum):  # pylint: disable=too-many-locals
    """Minimize releases subject to later pickup bounds and continued access."""

    limit = world.initial["limit",]
    weights = dict(limit.weights)
    opt = z3.Optimize()
    held = {}
    choices = []
    state = world.initial.copy()
    for turn, action in enumerate(plan):
        key, value = action.effect
        pickup = key[0] == "parent" and value == limit.holder
        if pickup and turn > index:
            for item, present in held.items():
                if not (release := world.release(item, action.source)):
                    continue
                use = z3.Bool(f"release_{turn}_{item}")
                opt.add(z3.Implies(use, present))
                held[item] = z3.And(present, z3.Not(use))
                choices.append((use, turn, release))
        _update(action, limit.holder, held, state, opt)
        if pickup and turn > index:
            recovered = (turn - index - 1) // limit.period if limit.period else 0
            opt.add(
                z3.PbLe(
                    [(b, weights[j]) for j, b in held.items()],
                    min(maximum + limit.multiplier * recovered, limit.maximum),
                )
            )
    if choices:
        opt.minimize(z3.Sum([z3.If(use, 1, 0) for use, _, _ in choices]))
        if opt.check() == z3.sat:
            model = opt.model()
            for use, turn, release in reversed(choices):
                if z3.is_true(model.eval(use)):
                    plan.insert(turn, release)


def _period(ops, item, prop):
    """Match a guarded unit increment driven by a resetting countdown."""
    for write in ops.values():
        if write["op"] != "put_prop" or write["operands"][:2] != [
            {"small": item},
            {"small": prop},
        ]:
            continue
        addop = ops.get(_result(write["origins"][2]), {})
        if addop.get("op") != "add" or _constant(addop["origins"][1]) != 1:
            continue
        load = ops.get(_result(addop["origins"][0]), {})
        if load.get("op") != "get_prop" or load["operands"] != write["operands"][:2]:
            continue
        for guard in write["guards"]:
            test = ops[guard["pc"]]
            if test["op"] != "jz" or not guard["when"]:
                continue
            var = test["operands"][0].get("variable")
            if any(
                i["op"] == "dec"
                and i["next"] == test["pc"]
                and i["operands"] == [{"small": var}]
                for i in ops.values()
            ):
                for i in ops.values():
                    if (
                        i["op"] == "store"
                        and guard in i.get("guards", ())
                        and i["operands"][0] == {"small": var}
                    ):
                        return _constant(i["origins"][1])
    return None


def _update(action, holder, held, state, opt):
    for k, v, pos in action.requires:
        if k[0] == "parent" and v == holder and pos and k[1] in held:
            opt.add(held[k[1]])
        if k[0] == "light":
            opt.add(
                z3.Or(
                    [
                        present
                        for item, present in held.items()
                        if state.get(("flag", item, k[2]))
                    ]
                )
            )
    for k, v in action.writes:
        state[k] = v
        if k[0] == "parent":
            if v == holder:
                held[k[1]] = z3.BoolVal(True)
            else:
                held.pop(k[1], None)

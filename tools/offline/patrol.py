"""Identify cyclic object motion through filtered sibling lists."""

import z3

from .effects import ROOM


def _scan(ops, ins):
    match ins.get("origins"):
        case [[{"constant": actor}], links] if len(links) == 2:
            reads = [ops.get(o.get("result"), {}) for o in links]
        case _:
            return None
    if {i.get("op") for i in reads} != {"get_child", "get_sibling"}:
        return None
    cursor = ins["operands"][1].get("variable")
    if not cursor or not all(i["store"] == cursor for i in reads):
        return None
    child = next(i for i in reads if i["op"] == "get_child")
    filters = []
    for g in ins.get("guards", ()):
        t = ops[g["pc"]]
        if (
            t["op"] == "test_attr"
            and t["origins"][0] == links
            and t["branch"]["to"] < child["pc"]
        ):
            filters.append((t["operands"][1].get("small"), g["when"]))
    if filters:
        return actor, child["operands"][0].get("small"), filters
    return None


def cycles(ir, initial):
    """Yield patrols in their initial phase. The period assumes one step per input."""
    objects = {o["id"]: o for o in ir["objects"]}
    for body in ir["routines"]:
        ops = {i["pc"]: i for i in body["instructions"]}
        for ins in ops.values():
            if ins["op"] != "insert_obj" or not (pattern := _scan(ops, ins)):
                continue
            actor, root, filters = pattern
            item = objects.get(root, {}).get("child")
            seen, path = set(), []
            while item and item not in seen:
                seen.add(item)
                if all(
                    initial.get(("flag", item, bit)) == value for bit, value in filters
                ):
                    path.append(item)
                item = objects[item]["sibling"]
            start = initial.get(("parent", actor))
            if start in path:
                i = path.index(start)
                yield actor, path[i:] + path[:i]


def separation(plan, patrols, bound):
    """Choose a minimal initial delay avoiding arrival and departure collisions."""
    opt = z3.Optimize()
    delay = z3.Int("delay")
    opt.add(0 <= delay, delay + len(plan) <= bound)
    for _, path in patrols:
        slots = {room: i for i, room in enumerate(path)}
        for i, action in enumerate(plan):
            key, target = action.effect
            room = target if key == ROOM else action.source
            if room in slots:
                for t in (i, i + 1):
                    opt.add((delay + t) % len(path) != slots[room])
    opt.minimize(delay)
    if opt.check() != z3.sat:
        return None
    return opt.model().eval(delay).as_long()

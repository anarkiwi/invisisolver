"""Recover simultaneous custody changes guarded by a carrier and a state test."""

from collections import defaultdict

from tools import action_sites, story_ops, victory_slice


def moves(fn, equipment):
    """Group literal equipment moves by control dependencies and destination."""
    groups = defaultdict(lambda: defaultdict(list))
    for effect in fn["effects"]:
        if effect["op"] == "move":
            obj, dest = effect["args"]
            slot = dest.get("global", {}).get("slot")
            if obj.get("word") in equipment and slot is not None:
                guards = fn["guards"].get(str(effect["pc"]), [])
                groups[tuple(map(tuple, guards))][slot].append(obj["word"])
    return groups.items()


def requirement(fn, guards, parser, item):
    """Match a unary action, carrier relationship and exact global equality."""
    tests = [victory_slice.predicate(fn, *g) for g in guards]
    if len(tests) != 3 or not all(key and truth for key, _, truth in tests):
        return None
    conditions = story_ops.bindings(tests, parser)
    actions = conditions.pop("action", ())
    carriers = conditions.pop(f"parent:{item}", ())
    if not actions or len(carriers) != 1 or len(conditions) != 1:
        return None
    ((key, values),) = conditions.items()
    if not key.startswith("global:") or len(values) != 1:
        return None
    return actions, {
        "item": item,
        "carrier": carriers[0],
        "condition": key,
        "value": values[0],
    }


def commands(ir, actions, items):
    """Render the accepted unary action for the item and its released siblings."""
    for form in ir["grammar"]["forms"]:
        if form["action"] in actions and form["arity"] == 1:
            for row in form["templates"]:
                template = row["template"]
                if template and "<direct>" in template:
                    yield [
                        template.replace("<direct>", ir["objects"][str(i)])
                        for i in items
                    ]
                    break


def transfers(ir, equipment, room):
    """Find actions taking one required item and releasing others into the room."""
    functions, _, roles = action_sites.handler_index(ir)
    parser = victory_slice.parser_roles(functions, roles)
    (actor,) = (k for k, role in roles.items() if role == "actor")
    for fn in functions.values():
        for guards, destinations in moves(fn, equipment):
            if len(destinations[actor]) != 1 or not destinations[room]:
                continue
            if match := requirement(fn, guards, parser, destinations[actor][0]):
                actions, condition = match
                for cmds in commands(
                    ir, actions, destinations[actor] + destinations[room]
                ):
                    yield {
                        **condition,
                        "released": destinations[room],
                        "commands": cmds,
                    }

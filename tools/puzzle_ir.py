"""Infer candidate acquisition dependencies from guarded V3 object callbacks."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
from itertools import product

from tools import access, action_sites, dispatch, room_map, victory_slice, world


def guards(fn, effect):
    """Positive and negative dominating expressions at an effect."""
    tests = dict(fn["guards"].get(str(effect["pc"]), []))
    for expr in fn["defs"].values():
        if expr["pc"] in tests:
            yield expr, tests[expr["pc"]]


def literals(expr, roles, role):
    """Literal alternatives compared with one parser register."""
    if expr["op"] != "eq_any":
        return set()
    head, *args = expr["args"]
    slot = head.get("global", {}).get("slot")
    if roles.get(f"global:{slot}") != role:
        return set()
    return {v["word"] for v in args if "word" in v}


def fixed_load(helper):
    """Match a loop merging a recursive weight with a constant increment."""
    defs = helper["defs"]
    for expr in defs.values():
        if not isinstance(expr["op"], dict) or "phi" not in expr["op"]:
            continue
        terms = [defs.get(str(a.get("ref")), {}) for a in expr["args"]]
        if len(terms) != 2 or not all(t.get("op") == "add" for t in terms):
            continue
        if terms[0]["args"][0] != terms[1]["args"][0]:
            continue
        weights = {k: v for t in terms for k, v in t["args"][1].items()}
        if "word" in weights and "result" in weights:
            for test in defs.values():
                if test["op"] == "attribute" and "word" in test["args"][1]:
                    return test["args"][1]["word"], weights["word"]
    return None


def loads(functions, direct, actor, actor_slot=None):
    """Recognize weight(item) + weight(actor) > global in the take helper."""

    def receiver(arg):
        return arg == {"word": actor} or (
            actor_slot is not None and arg.get("global", {}).get("slot") == actor_slot
        )

    for fn in functions.values():
        calls = {e["pc"]: e["args"] for e in fn["effects"] if e["op"] == "call"}
        if not any(
            e["op"] == "move"
            and receiver(e["args"][1])
            and e["args"][0].get("global", {}).get("slot") == direct
            for e in fn["effects"]
        ):
            continue
        for expr in fn["defs"].values():
            if expr["op"] != "signed_gt":
                continue
            left, right = expr["args"]
            add = fn["defs"].get(str(left.get("ref")), {})
            if add.get("op") != "add" or "global" not in right:
                continue
            first, second = (calls.get(v.get("result"), []) for v in add["args"])
            if not (
                len(first) == len(second) == 2
                and first[0] == second[0]
                and first[1].get("global", {}).get("slot") == direct
                and receiver(second[1])
            ):
                continue
            helper = functions.get(2 * first[0].get("word", 0))
            if not helper:
                continue
            yield from weight_model(helper, first[0], actor, right["global"]["slot"])


def weight_model(helper, target, actor, limit):
    """Bind recursive child exceptions to the active actor's load test."""
    props = {
        d["args"][1]["word"]
        for d in helper["defs"].values()
        if d["op"] == "property"
        and d["args"][0] == {"input": 0}
        and "word" in d["args"][1]
    }
    exclude = {
        test["args"][1]["word"]
        for e in helper["effects"]
        if e["op"] == "call" and e["args"][0] == target
        for test, truth in guards(helper, e)
        if not truth and test["op"] == "attribute" and "word" in test["args"][1]
    }
    if not exclude and len(props) == 1:
        if fixed := fixed_load(helper):
            yield {
                "actor": actor,
                "property": props.pop(),
                "excluded": fixed[0],
                "increment": fixed[1],
                "limit": limit,
            }
    if len(props) == len(exclude) == 1:
        yield {
            "actor": actor,
            "property": props.pop(),
            "excluded": exclude.pop(),
            "limit": limit,
        }


def guarded_values(fn, effect, roles, role):
    """Collect candidate values from positive parser tests."""
    return {
        v
        for test, truth in guards(fn, effect)
        if truth
        for v in literals(test, roles, role)
    }


def barriers(callbacks, door, roles, take):
    """Join door-open flag tests to object callbacks that set those flags."""
    flags = {
        test["args"][0]["global"]["slot"]
        for fn in callbacks[door]
        for e in fn["effects"]
        if e["op"] == "set_attribute" and e["args"][0] == {"word": door}
        for test, truth in guards(fn, e)
        if not truth and test["op"] == "zero" and "global" in test["args"][0]
    }
    for obj, handlers in callbacks.items():
        for fn in handlers:
            if not any(
                isinstance(e["op"], dict)
                and e["op"].get("store_global") in flags
                and e["args"][0].get("word")
                and any(
                    truth and literals(test, roles, "action") & take
                    for test, truth in guards(fn, e)
                )
                for e in fn["effects"]
            ):
                continue
            for effect in fn["effects"]:
                if effect["op"] == "set_attribute" and effect["args"][0] == {
                    "word": obj
                }:
                    yield from product(
                        [obj], guarded_values(fn, effect, roles, "indirect")
                    )


def transfers(callbacks, roles, key, actor):
    """Find scoped binary actions that transfer an object to the actor."""
    for tool, handlers in callbacks.items():
        for fn in handlers:
            for effect in fn["effects"]:
                if effect["op"] != "move" or effect["args"] != [
                    {"word": key},
                    {"word": actor},
                ]:
                    continue
                actions = guarded_values(fn, effect, roles, "action")
                targets = guarded_values(fn, effect, roles, "indirect") - {tool}
                yield from product([tool], actions, targets)


def object_handlers(functions, roots, directions):
    """Map object properties to decoded callbacks."""
    callbacks = defaultdict(list)
    for routine, labels in roots.items():
        for label in labels:
            if label.startswith("property:") and routine in functions:
                _, obj, prop = label.split(":")
                if prop not in directions:
                    callbacks[int(obj)].append(functions[routine])
    return callbacks


def gated_targets(task, fields, graph):
    """Regress possession through gates dominating the object's starting room."""
    by_actor = {}
    for group in task["goals"].values():
        for fact in group:
            if "parent" not in fact or not fact["parent"][1]:
                continue
            target, actor = fact["parent"]
            if actor not in by_actor:
                start = fields[f"parent:{actor}"]["initial"]
                by_actor[actor] = list(room_map.gates(graph, start))
            room = fields[f"parent:{target}"]["initial"]
            for dest, door in by_actor[actor]:
                if dest == room:
                    yield target, actor, door


def infer_rules(callbacks, roles, targets, take):
    """Regress a gate through its release flag and tool transfer."""
    bindings = defaultdict(lambda: defaultdict(set))
    acquisitions = set()
    dependencies = set()
    for target, actor, door in targets:
        for lock, key in barriers(callbacks, door, roles, take):
            for tool, action, other in transfers(callbacks, roles, key, actor):

                bindings[tool][action].add(other)
                acquisitions.add((target, actor))
                dependencies.add((actor, door, lock, key, tool))
    return bindings, acquisitions, dependencies


def compile_task(story, solver, task):
    """Preserve scored goals and attach only object, grammar and load metadata."""
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(solver, story, data, fields, ["--handlers"])
    if ir["story_sha256"] != task["story_sha256"]:
        raise ValueError("story mismatch")
    functions, _, slots = action_sites.handler_index(ir)
    direct = {v: k for k, v in slots.items()}.get("direct")

    take = {
        g["action"]
        for g in ir["grammar"]["forms"]
        if any(t["template"] == "get <direct>" for t in g["templates"])
    }
    graph = room_map.compile_graph(ir, roots, fields)
    bindings, acquisitions, dependencies = infer_rules(
        object_handlers(functions, roots, ir["grammar"]["directions"]),
        victory_slice.parser_roles(ir["functions"], slots),
        gated_targets(task, fields, graph),
        take,
    )
    return dict(
        task,
        access=access.compile_access(graph, dependencies),
        inference={
            "supports": [
                {"parent": list(pair)}
                for pair in sorted(
                    {
                        (item, actor)
                        for actor, _, *items in dependencies
                        for item in items
                    }
                )
            ],
            "bindings": {
                str(k): [[a, sorted(ids)] for a, ids in sorted(v.items())]
                for k, v in bindings.items()
            },
            "loads": [
                dict(rule, target=target)
                for target, actor in sorted(acquisitions)
                for rule in loads(functions, direct, actor)
            ],
        },
    )


def main():
    """Write a story-bound task for the inferred search policy."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("task", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args()
    print(
        json.dumps(
            compile_task(args.story, args.solver, json.loads(args.task.read_bytes())),
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()

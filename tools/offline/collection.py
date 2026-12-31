"""Recover a guarded object count from a V3 score assignment."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Collection:
    """The count is the original target, independent of the reduced query."""

    holder: int
    bit: int
    count: int
    setter: int
    walk: int


def _count_bits(ops, walk):
    sibling = walk["sibling"]
    for step in walk["reductions"]:
        if step["delta"] != 1:
            continue
        for guard in ops[step["pc"]]["guards"]:
            test = ops[guard["pc"]]
            if test["op"] != "test_attr" or not guard["when"]:
                continue
            objects, bits = test["origins"]
            if {"result": sibling} not in objects:
                continue
            if not any(
                child.get("op") == "get_child"
                and child["origins"] == [[{"variable": 1}]]
                for origin in objects
                for child in [ops.get(origin.get("result"), {})]
            ):
                continue
            if len(bits) == 1 and "constant" in bits[0]:
                yield bits[0]["constant"]


def _counts(ops, walks, setter):
    for guard in ops[setter]["guards"]:
        test = ops[guard["pc"]]
        if not guard["when"] or test["op"] != "je":
            continue
        match test["origins"]:
            case [[{"result": pc}], [{"constant": count}]]:
                call = ops[pc]
            case _:
                continue
        match call:
            case {
                "call": {"targets": [routine]},
                "origins": [_, [{"constant": holder}]],
            }:
                for walk in walks:
                    if walk["routine"] == routine:
                        for bit in _count_bits(ops, walk):
                            yield Collection(holder, bit, count, setter, routine)
            case _:
                continue


def recover(ir, score):
    """Trace score -> equality -> child traversal -> guarded unit increment."""
    ops = {i["pc"]: i for r in ir["routines"] for i in r["instructions"]}
    found = {
        goal
        for counter in ir["totals"]["counters"]
        if counter["variable"] == 17
        for setter in counter["setters"]
        if setter["expression"] == {"constant": score}
        for goal in _counts(ops, ir["totals"]["walks"], setter["pc"])
    }
    if len(found) != 1:
        raise ValueError("expected a unique guarded collection count")
    return found.pop()

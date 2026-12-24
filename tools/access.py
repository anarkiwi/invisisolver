"""Compile typed movement tests and object prerequisites for live routing."""

from collections import defaultdict

from tools import execute_ir


def fold_test(test, source):
    """Fold room and direction operands, retaining live guards as typed data."""
    key = test.get("field")
    if not key or test.get("parser"):
        return None
    if key == "global:0" or "direction" in test:
        return (
            bool(
                execute_ir.evaluate(
                    None, test["op"], [test.get("direction", source), *test["values"]]
                )
            )
            == test["truth"]
        )
    kind, *indexes = key.split(":")
    op = test["op"]
    if kind == "attribute" and op == "zero":
        return {"attribute": [*map(int, indexes), not test["truth"]]}
    if kind == "global" and op in ("zero", "eq_any", "signed_gt", "signed_lt"):
        return {"global": [int(indexes[0]), op, test["values"], test["truth"]]}
    return None


def compile_access(graph, dependencies):
    """Keep direction IDs, never walkthrough steps or executable strings."""
    edges = {name: [] for name in graph["rooms"]}
    for edge in graph["edges"]:
        if edge["kind"] not in ("property", "routine") or edge["object"] == edge["to"]:
            continue
        tests = [fold_test(t, edge["object"]) for t in edge["guards"]]
        if False in tests:
            continue
        arc = {
            "to": edge["to"],
            "direction": int(edge["field"].split(":")[2]),
            "door": edge.get("door"),
            "unknown": None in tests or (not tests and edge["kind"] == "routine"),
            "guards": [t for t in tests if isinstance(t, dict)],
        }
        options = edges[str(edge["object"])]
        if arc not in options:
            options.append(arc)
    required = defaultdict(set)
    for _, door, lock, key, tool in dependencies:
        required[door].update((lock, key))
        required[key].add(tool)
    return {
        "edges": edges,
        "requires": {str(obj): sorted(ids) for obj, ids in required.items()},
    }

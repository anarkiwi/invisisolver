"""Compile prompt predicates and audit actual write order independently."""

from collections import defaultdict


def field_value(fact):
    """Encode a parent or single attribute as a native masked comparison."""
    obj, field, value = fact
    if field == "parent":
        return {"object": obj, "field": 4, "mask": 255, "after": value}
    mask = 128 >> (field % 8)
    return {"object": obj, "field": field // 8, "mask": mask, "after": mask * value}


def _objects(row):
    direct = [w for w in row["writes"] if w["object"] == "direct"]
    moves = [w for w in direct if w["op"] == "move"]
    flips = [
        w
        for w in direct
        if w["op"] in ("set_attribute", "clear_attribute")
        and [*w["effect"][:2], 1 - w["effect"][2]] in w["guards"]
    ]
    if moves:
        return "transfer", moves + [
            w for w in row["overrides"] if w["effect"][1] == "parent"
        ]
    if flips:
        return "toggle", flips + [
            w for w in row["overrides"] if w["effect"][1] != "parent"
        ]
    return None, []


def alternatives(choices):
    """Select by binding and handler structure without any demonstrated writes."""
    if len(choices) != 1 or not choices[0]["room"]:
        return None, []
    row = choices[0]
    if row["direction"] is None:
        return _objects(row)
    if not row["writes"] or not row["writes"][0]["redirects"]:
        return None, []
    write = row["writes"][0]
    return "redirect", [write] + [
        {
            "effect": [row["actor"], "parent", r["to"]],
            "guards": write["guards"],
            "pc": r["move"],
        }
        for r in write["redirects"]
        if r["object"].get("word", row["actor"]) == row["actor"]
    ]


def compile_outcomes(rows):
    """Retain guard conjunctions per alternative, including shared destinations."""
    result = {}
    for i, choices in rows.items():
        kind, writes = alternatives(choices)
        if writes:
            options = []
            for write in writes:
                option = dict(
                    field_value(write["effect"]),
                    guards=[field_value(g) for g in write["guards"]],
                )
                if option not in options:
                    options.append(option)
            result[i] = (kind, options)
    return result


def compose(writes):
    """Fold ordered writes to net prompt facts, retaining intermediate values."""
    chains = defaultdict(list)
    for write in writes:
        key = write["object"], write["field"]
        path = chains[key]
        if path and path[-1]["after"] != write["before"]:
            raise ValueError(f"discontinuous writes for {key}")
        path.append(write)
    net = {
        (*key, path[-1]["after"])
        for key, path in chains.items()
        if path[0]["before"] != path[-1]["after"]
    }
    return net, list(chains.values())


def compare(turn, actual, counts):
    """Cross-check composed writes against the independent prompt memory diff."""
    net, chains = compose(turn["writes"])
    counts["writes"] += len(turn["writes"])
    counts["callback_writes"] += sum(w["callback"] is not None for w in turn["writes"])
    counts["repeated"] += sum(len(path) > 1 for path in chains)
    counts["net"] += len(net)
    counts["verified"] += len(net & actual)
    counts["other"] += len(actual - net)
    if net - actual:
        raise ValueError(f"turn {turn['turn']} has inconsistent writes")
    return chains


def score(choices, state, actual, counts, report):
    """Score the same disjunction against a replay excluded from compilation."""
    kind, writes = alternatives(choices)
    if not writes:
        return
    enabled = [
        w
        for w in writes
        if tuple(w["effect"]) not in state
        and all(tuple(g) in state for g in w["guards"])
    ]
    matched = [w for w in enabled if tuple(w["effect"]) in actual]
    counts[kind + "_unique"] += len({tuple(w["effect"]) for w in enabled}) == 1
    counts[kind] += 1
    counts[kind + "_matched"] += bool(matched)
    report["outcome"] = {
        "class": kind,
        "enabled": len(enabled),
        "matched": [w["effect"] for w in matched],
    }


def counter_writes(turn):
    """Retain tested callback counters followed by a recorded object instruction."""
    sites = defaultdict(set)
    for write in turn["writes"]:
        if callback := write["callback"]:
            sites[callback["call_pc"], callback["routine"]].add(write["pc"])
    for counter in turn["counters"]:
        callback = counter["callback"]
        if callback and counter["tests"]:
            pcs = sites[callback["call_pc"], callback["routine"]].intersection(
                counter["subsequent_writes"]
            )
            if pcs:
                yield dict(counter, object_sites=sorted(pcs))

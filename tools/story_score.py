"""Recover a score gate, one-time points and container deposits from V3 IR."""

from tools import model, transitions


def threshold(index, grammar, room):
    """Follow a conditional exit through its flag setter to the equality test."""
    (flag,) = {
        row["condition"]
        for row in model.exits(index.fields, grammar["directions"])
        if row.get("to") == room and "condition" in row
    }
    (site,) = [key for key, value in index.writers[flag] if value.get("word")]
    setter = index.describe(site)
    ((score, maximum),) = [
        (r["field"], r["in"][0])
        for test in setter["guards"]
        for r in test["reads"]
        if r["field"].startswith("global:")
        and len(r.get("in", [])) == 1
        and r["in"][0] > 0
    ]
    return setter["routine"], score, maximum, flag


def awards(index, routine):
    """Locate score contributions passed by property or global to the common adder."""
    properties = set()
    bonuses = set()
    for fn in index.functions.values():
        for effect in fn["effects"]:
            args = effect["args"]
            if (
                effect["op"] != "call"
                or len(args) != 2
                or args[0].get("word") != routine // 2
            ):
                continue
            key = transitions.source(fn, args[1])
            if key and key.startswith("property:*:"):
                properties.add(int(key.split(":")[2]))
            if key and key.startswith("global:"):
                bonuses.add(key)
    (prop,) = sorted(properties)
    return prop, sum(index.fields[k]["initial"] for k in bonuses)


def container(index, score):
    """Locate the child-property sum added to base score and its default holder."""
    for site, value in index.writers[score]:
        owner = index.sites[site][0]
        fn = index.functions[owner]
        expr = fn["defs"].get(str(value.get("ref")), {})
        if expr.get("op") != "add":
            continue
        calls = {arg["result"] for arg in expr["args"] if "result" in arg}
        for effect in fn["effects"]:
            if effect["pc"] not in calls or effect["op"] != "call":
                continue
            total = index.functions[effect["args"][0]["word"] * 2]
            fields = {transitions.location(e) for e in total["defs"].values()}
            if "child:*" in fields:
                (prop,) = {
                    int(k.split(":")[2])
                    for k in fields
                    if k and k.startswith("property:*:")
                }
                yield total["defaults"][0], prop


def budget(index, grammar, room):
    """Require intact objects only when their points exhaust the winning budget."""
    routine, score, maximum, flag = threshold(index, grammar, room)
    collect, bonus = awards(index, routine)
    ((holder, deposit),) = container(index, score)
    points = {
        int(k.split(":")[1]): v["initial"]
        for k, v in index.fields.items()
        if k.startswith("property:") and k.endswith(f":{collect}") and v["initial"]
    }
    deposits = {
        i: index.fields.get(f"property:{i}:{deposit}", {}).get("initial", 0)
        for i in points
    }
    if sum(points.values()) + sum(deposits.values()) + bonus != maximum:
        raise ValueError("unaccounted score sources")
    return {
        "holder": holder,
        "flag": flag,
        "score": score,
        "maximum": maximum,
        "items": sorted(i for i, v in deposits.items() if v),
        "visits": sorted(i for i, v in deposits.items() if not v),
    }

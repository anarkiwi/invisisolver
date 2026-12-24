"""Identify failure call sites and candidate survival resets in lifted V3 IR."""

from collections import defaultdict

from tqdm import tqdm

from tools import finite, finite_plan


def menus(functions):
    """Locate end menus offering both restart and quit."""
    for owner, fn in functions.items():
        operations = {
            e["op"].get("opaque") for e in fn["effects"] if isinstance(e["op"], dict)
        }
        if {"restart", "quit"} <= operations:
            yield owner


def dispatchers(functions, endings):
    """A shared loss wrapper prints its reason and unconditionally enters the menu."""
    for owner, fn in functions.items():
        effects = [e for e in fn["effects"] if e["op"] != "output"]
        if len(effects) != 1:
            continue
        (call,) = effects
        if (
            call["op"] == "call"
            and call["args"][0].get("word", 0) * 2 in endings
            and not fn["guards"].get(str(call["pc"]))
            and any(
                e["op"] == "output" and e["args"] == [{"input": 0}]
                for e in fn["effects"]
            )
        ):
            yield owner


def conditions(compiler, owner, pc, paths):
    """Prefer entry-state comparisons pulled through ordered counter writes."""
    if paths:
        for row in paths:
            relation = finite_plan.Relation(row)
            if relation.accepts() and all(
                values or not positive
                for _, values, positive in relation.guards.values()
            ):
                yield {
                    "basis": "entry",
                    "guards": row["guards"],
                    "params": row["params"],
                    "gaps": [gap for gap in row["gaps"] if gap != pc],
                    "deltas": row["deltas"],
                }
        return
    index = compiler.index
    guards, params, gaps, _ = finite.conditions(
        index.functions[owner], pc, index.roles, index.fields
    )
    yield {
        "basis": "site",
        "guards": guards,
        "params": params,
        "gaps": gaps,
        "deltas": {},
    }


def avoid(tests):
    """Invert each conjunct as a separate escape while keeping ranges compact."""
    ranges = {k for k, values, _ in tests if isinstance(values, dict)}
    for key, values, positive in tests:
        if key in ranges:
            yield [key, values, not positive]
    literals = [g for g in tests if g[0] not in ranges]
    for key, values, positive in finite_plan.normalize(literals).values():
        yield [key, sorted(values), not positive]


def hazards(compiler, losses):
    """Each alternative describes one potential failure under a single conjunction."""
    paths = defaultdict(list)
    for row in compiler.rules:
        if "sites" in row and "deltas" in row:
            for gap in row["gaps"]:
                paths[row["routine"], gap].append(row)
    index = compiler.index
    for owner, fn in tqdm(
        index.functions.items(), desc="failure roots", unit="routine"
    ):
        for call in fn["effects"]:
            if call["op"] != "call" or call["args"][0].get("word", 0) * 2 not in losses:
                continue
            pc = call["pc"]
            for path in conditions(compiler, owner, pc, paths[owner, pc]):
                yield {
                    "routine": owner,
                    "pc": pc,
                    "callback": any(
                        s.startswith("callback:") for s in index.roots[owner]
                    ),
                    "avoid": list(avoid(path["guards"])),
                    **path,
                }


def resets(compiler, threats):
    """Find external assignments restoring a threatened counter to its boot value."""
    counters = defaultdict(set)
    for threat in threats:
        if not threat["callback"]:
            continue
        guards = finite_plan.normalize(threat["guards"])
        for key, delta in threat["deltas"].items():
            test = guards.get(key)
            if test and delta > 0 and test[2] and compiler.initial[key] < min(test[1]):
                counters[key].add(threat["routine"])
    writers = defaultdict(set)
    for row in compiler.rules:
        for key in counters.keys() & row["effects"].keys():
            if (
                row["effects"][key] == compiler.initial[key]
                and row["routine"] not in counters[key]
            ):
                writers[key].add(row["routine"])
    for key in sorted(writers):
        yield {
            "field": key,
            "value": compiler.initial[key],
            "writers": sorted(writers[key]),
            "callbacks": sorted(counters[key]),
        }


def recover(compiler, ir):
    """Return recurring goals separately from alternative, potentially partial hazards."""
    endings = sorted(menus(compiler.index.functions))
    losses = sorted(dispatchers(compiler.index.functions, endings))
    threats = list(hazards(compiler, losses))
    repairs = list(resets(compiler, threats))
    return {
        "story_sha256": ir["story_sha256"],
        "menus": endings,
        "dispatchers": losses,
        "hazards": threats,
        "resets": repairs,
        "goals": [[r["field"], [r["value"]], True] for r in repairs],
    }

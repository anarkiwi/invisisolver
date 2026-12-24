"""Recover entry requirements of non-room outputs reached through direct calls."""

import json
import subprocess

from tools import finite_plan, victory_slice


def guards(fn, pc):
    """Normalize branch conditions controlling an instruction."""
    return [
        victory_slice.predicate(fn, *test) for test in fn["guards"].get(str(pc), ())
    ]


def sources(index, test):
    """Keep matching assignments and dynamic sources capable of satisfying a test."""
    key, _, _ = test
    for site, value in index.writers[key]:
        if "word" not in value or finite_plan.matches(value["word"], test):
            yield site


def entry(index, owner, pc):
    """Regress flags through unique local setters to their common external inputs."""
    fn = index.functions[owner]
    pending = guards(fn, pc)
    visited = set()
    while pending:
        test = pending.pop()
        key = test[0]
        if key not in index.fields or key in index.roles:
            continue
        writers = list(sources(index, test))
        if len(writers) == 1 and not finite_plan.matches(
            index.fields[key]["initial"], test
        ):
            site = writers[0]
            root, effect, _ = index.sites[site]
            if root == owner and site not in visited:
                visited.add(site)
                pending.extend(guards(fn, effect["pc"]))
                continue
        yield test


def calls(index, callee):
    """Keep separate call alternatives and their respective enabling writes."""
    for owner, fn in index.functions.items():
        for effect in fn["effects"]:
            if effect["op"] != "call" or effect["args"][0].get("word") != callee // 2:
                continue
            pc = effect["pc"]
            tests = list(finite_plan.normalize(entry(index, owner, pc)).values())
            yield {
                "routine": owner,
                "pc": pc,
                "guards": [(key, sorted(values), yes) for key, values, yes in tests],
                "producers": {test[0]: list(sources(index, test)) for test in tests},
            }


def indexed(args, index, goal):
    """Relift a computed variable access with indexed globals enabled."""
    owner = goal["routine"]
    ir = json.loads(
        subprocess.check_output(
            [args.solver, args.story, "--ir", "--paths", f"--routine={owner:x}"]
        )
    )
    fn = ir["functions"].get(str(owner))
    if fn and any(e["op"] == "output" and e["pc"] == goal["pc"] for e in fn["effects"]):
        callers = list(calls(index, owner))
        return dict(
            goal,
            status="indexed output",
            callers=callers,
            guards=guards(fn, goal["pc"]),
        )
    return goal

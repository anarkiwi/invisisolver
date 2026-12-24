"""Audit relaxed room reachability and a labelled output in a V3 story."""

import argparse
import json
from pathlib import Path

import z3

from tools import (
    dispatch,
    finite,
    finite_plan,
    model,
    panel,
    room_map,
    symbolic,
    victory_slice,
    world,
)

HERE = "global:0"


def location_calls(index, owner, tests):
    """Match constant event arguments on handlers of an object's parent."""
    props = {
        int(root.split(":")[2])
        for root in index.roots[owner]
        if root.startswith("property:")
    }
    event = finite_plan.normalize(tests).get("input:0")
    if event is None:
        return
    for routine, fn in index.functions.items():
        for effect in fn["effects"]:
            args = effect["args"]
            if effect["op"] != "call" or len(args) < 2 or "word" not in args[1]:
                continue
            prop = fn["defs"].get(str(args[0].get("ref")), {})
            if prop.get("op") != "property" or prop["args"][1].get("word") not in props:
                continue
            parent = fn["defs"].get(str(prop["args"][0].get("ref")), {})
            if parent.get("op") == "parent" and finite_plan.matches(
                args[1]["word"], event
            ):
                yield {
                    "routine": routine,
                    "pc": effect["pc"],
                    "event": args[1]["word"],
                    "parent_of": parent["args"][0],
                }


def terminal(index, ir, pc):
    """Check whether the local literal guards exactly characterize output."""
    trace = index.trace(pc)
    owner = trace["sites"][trace["output"]]["routine"]
    fn = index.functions[owner]
    tests = [
        victory_slice.predicate(fn, branch, truth)
        for branch, truth in fn["guards"][str(pc)]
    ]
    compiler = symbolic.Compiler({"fields": index.fields, "functions": ir["functions"]})
    live = compiler.summary(owner, 0, pc).live
    reads = [index.demand(owner, *test) for test in tests]
    return {
        "site": trace["output"],
        "roots": index.roots[owner],
        "guards": reads,
        "location_calls": list(location_calls(index, owner, tests)),
        "equivalent": equivalent(compiler, live, tests),
    }, trace["sites"]


def equivalent(compiler, live, tests):
    """Prove both directions only for supported entry-state expressions."""
    terms = []

    for key, values, positive in tests:
        if key.startswith("input:"):
            value = symbolic.PARAMS[int(key.split(":")[1])]
        elif key.startswith("global:"):
            value = compiler.memory.read(symbolic.ENTRY, key)
        else:
            break
        terms.append(z3.Or(*(value == n for n in values)) == positive)

    check = z3.Solver()
    check.add(z3.Xor(live, z3.And(*terms)))
    return (
        len(terms) == len(tests)
        and not compiler.unsupported
        and check.check() == z3.unsat
    )


def reach(projection, rooms, index):
    """Observe simultaneous worklist waves and retain unmet exit guards."""
    rules = projection["rules"]
    exits = [r for r in rules if "exit" in r and HERE in r["effects"]]
    actors = {key for r in exits for key in r["effects"] if key.startswith("parent:")}
    (actor,) = actors
    initial = dict(projection["initial"])
    initial[HERE] = initial[actor]
    walking, _ = finite_plan.closure(initial, exits)
    seeds = set()

    def snapshot(domains):
        reached = rooms.intersection(domains[HERE])
        blocked = []
        for rule in exits:
            dest = rule["effects"][HERE]
            if dest in reached or int(rule["exit"].split(":")[1]) not in reached:
                continue
            missing = []
            for key, values, positive in rule["guards"]:
                if not finite_plan.intersect(
                    domains[key], finite_plan.normalize([(key, values, positive)])[key]
                ):
                    read = index.demand(rule["routine"], key, values, positive)
                    seeds.update(read.get("writers", ()))
                    missing.append(read)
            if missing:
                blocked.append({"exit": rule["exit"], "to": dest, "missing": missing})
        return {"rooms": sorted(reached), "blocked": blocked}

    waves = []

    def observe(domains):
        row = snapshot(domains)
        if not waves or row != waves[-1]:
            waves.append(row)

    region = snapshot(walking)
    observe({k: {v} for k, v in initial.items()})
    finite_plan.closure(initial, rules, observe=observe)
    return {
        "walking": region,
        "waves": waves,
        "unreached": sorted(rooms.difference(waves[-1]["rooms"])),
        "sites": index.dependencies(seeds),
    }


def entrances(goal, projection, index, rooms):
    """Trace exit prerequisites even if satisfied before reaching the source."""
    targets = rooms.intersection(
        int(root.split(":")[1])
        for root in goal["roots"]
        if root.startswith("property:")
    )
    seeds = set()
    goal["entrances"] = []
    for rule in projection["rules"]:
        if "exit" not in rule or rule["effects"].get(HERE) not in targets:
            continue
        guards = [
            index.demand(rule["routine"], *test)
            for test in rule["guards"]
            if not test[0].startswith("parent:")
        ]
        goal["entrances"].append(
            {"exit": rule["exit"], "to": rule["effects"][HERE], "guards": guards}
        )
        for guard in guards:
            seeds.update(guard.get("writers", ()))
    return index.dependencies(seeds)


def analyze(story, solver, pc):
    """Freeze story-only results before optional command replay."""
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        solver, story, data, fields, ["--handlers"], paired=True
    )
    projection = finite.compile_ir(story, solver, data, fields, ir)
    rooms = room_map.rooms_for(
        list(model.exits(fields, ir["grammar"]["directions"])), fields
    )
    index = victory_slice.Slice(ir, roots, fields)
    result = reach(projection, rooms, index)
    result["story_sha256"] = ir["story_sha256"]
    if pc is not None:
        result["terminal"], sites = terminal(index, ir, pc)
        result["sites"].update(sites)
        result["sites"].update(entrances(result["terminal"], projection, index, rooms))
    result["definitions"] = index.definitions(result["sites"])
    return result


def main(argv=None):
    """Write a JSON report with optional held-out room coverage."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("--commands", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--terminal-pc", type=int)
    parser.add_argument("--seed", type=int, default=1)
    args = parser.parse_args(argv)
    report = analyze(args.story, args.solver, args.terminal_pc)
    if args.commands:
        commands = args.commands.read_text(encoding="utf8").splitlines()
        turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
        seen = {g["after"] for t in turns for g in t["globals"] if g["global"] == 0}
        report["audit"] = {
            "visited": sorted(seen),
            "missed": sorted(seen.difference(report["waves"][-1]["rooms"])),
        }
    print(json.dumps(report))


if __name__ == "__main__":
    main()

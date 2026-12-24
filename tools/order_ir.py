"""Erase sibling order in guided plans and synthesize schedules from VM footprints."""

import argparse
from collections import defaultdict
from itertools import pairwise
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from tqdm import tqdm

from tools import causal_order, model, panel, plan_study, world


def scopes(plan):
    """Descend through the final retry wrapper without moving across checkpoints."""
    name = "main"
    while True:
        yield name
        retry = plan[name][-1].get("retry")
        if not retry or len(retry[1]) != 1 or "call" not in retry[1][0]:
            return
        name = retry[1][0]["call"]


def split(op, rooms, orders):
    """Cut a guide at returns to its destination or individual addressed inputs."""
    if not op.keys() & {"route", "guarded"}:
        yield op
        return
    (kind,) = op
    start, end, *guard = op[kind]
    target = rooms.get(end - 1, (None, None))[1]
    for i in range(start, end - 1):
        src, dest = rooms.get(i, (None, None))
        if orders or (dest == target and src != dest):
            yield {kind: [start, i + 1, *guard]}
            start = i + 1
    yield {kind: [start, end, *guard]}


def blocks(body, row):
    """Keep checks and captures with their producer. Retain branch internals."""
    rooms = {index: (src, dest) for _, index, src, dest in row["guide_steps"]}
    pending = []
    units = []
    for item in body:
        for op in split(item, rooms, row["game"] == "suspended"):
            if op.keys() & {"mark", "require", "capture", "bind", "label"}:
                (units[-1] if units else pending).append(op)
            else:
                units.append([*pending, op])
                pending = []
    return units


def mark(plan, row):
    """Tag each block on the retained path, including nested retries."""
    marked = plan.copy()
    pieces = {}
    for scope in scopes(plan):
        units = blocks(plan[scope], row)
        if len(units) < 2:
            continue
        tagged = []
        pieces[scope] = {}
        for unit in units:
            key = sha256(
                json.dumps([scope, unit], sort_keys=True).encode()
            ).hexdigest()[:16]
            if key in pieces[scope]:
                raise ValueError("duplicate operation")
            pieces[scope][key] = unit
            tagged.extend([{"mark": key}, *unit, {"mark": key + "!"}])
        marked[scope] = tagged
    return marked, pieces


def globals_used(node):
    """Limit global context to explicitly named puzzle fields, excluding score/time."""
    if isinstance(node, list):
        for item in node:
            yield from globals_used(item)
    if isinstance(node, dict):
        if "global" in node and node["global"] > 2:
            yield f'global:{node["global"]}'
        for item in node.values():
            yield from globals_used(item)


def projection(fields, turns, plan, timers):
    """Index varying semantic fields by byte address."""
    changing = {key for turn in turns for key, _, _ in model.deltas(turn)}
    keep = {"global:0", *globals_used(plan), *timers}
    addresses = defaultdict(set)
    for key in sorted(changing):
        if key not in keep and not key.startswith(
            ("parent:", "attribute:", "property:")
        ):
            continue
        entry = fields[key]
        for address in range(entry["address"], entry["address"] + entry["width"]):
            addresses[address].add(key)
    return addresses


def transition(turns, addresses):
    """Model a single observed path as entry guards and net conditional effects."""
    inputs = set()
    written = set()
    effects = {}
    for turn in turns:
        footprint = turn["accesses"]
        for addr in footprint["inputs"]:
            if addr not in written:
                inputs.update(addresses.get(addr, ()))
        written.update(footprint["writes"])
        effects.update((k, v) for k, _, v in model.deltas(turn))
    return inputs, effects


def compile_scope(keys, positions, turns, addresses, initial):
    """Discard offsets after extracting facts at each marked boundary."""
    actions = {}
    relevant = set().union(*addresses.values())
    entry = min(positions[key] for key in keys)
    state = initial.copy()
    for t in turns[: entry + 1]:
        state.update((k, v) for k, _, v in model.deltas(t))
    start = {k: state[k] for k in relevant}
    for key in keys:
        b = positions[key + "!"]
        if positions[key] != entry or b <= entry:
            raise ValueError("invalid block boundary")
        reads, writes = transition(turns[entry + 1 : b + 1], addresses)
        actions[key] = {
            "needs": {k: state[k] for k in reads},
            "effects": {
                k: v for k, v in writes.items() if k in relevant and state[k] != v
            },
            "terminal": b == len(turns) - 1,
        }
        state.update(writes)
        entry = b
    return start, actions


def extract(solver, root, game, output):
    """Learn contracts on a single seed. Markers must preserve the command trace."""
    story, guide = plan_study.inputs(root, game)
    cmd = [solver, story, "--" + game, guide]
    plan = json.loads(plan_study.invoke([*cmd, "--show-plan"]))
    row = json.loads(plan_study.invoke([*cmd, "1"]))
    marked, pieces = mark(plan, row)
    path = output / (game + ".json")
    path.write_text(json.dumps(marked), encoding="utf8")
    traced = json.loads(plan_study.invoke([*cmd, "1", "--plan=" + str(path)]))
    if row["commands"] != traced["commands"]:
        raise ValueError("changed traced plan")
    trace = panel.trace_report(solver, story, 1, row["commands"], ["--accesses"])
    return plan, pieces, contracts_for(story, plan, pieces, traced, trace), traced


def contracts_for(story, plan, pieces, traced, trace):
    """Map callback counters and observed semantic fields to block contracts."""
    turns = trace["turns"]
    timers = {
        f'global:{t["global"]}' for t in trace["timer_candidates"] if t["global"] > 2
    }
    fields = world.inventory(story.read_bytes())
    addresses = projection(fields, turns, plan, timers)
    initial = {k: f["initial"] for k, f in fields.items()}
    contracts = {
        name: compile_scope(
            units, dict(traced["milestones"]), turns, addresses, initial
        )
        for name, units in pieces.items()
    }
    return contracts


def schedule(contract):
    """Measure ambiguity before and after restoring object and global guards."""
    initial, actions = contract
    result = {}
    for name, prefix in [
        ("parents", ("parent:",)),
        ("objects", ("parent:", "attribute:", "property:")),
        ("full", ("",)),
    ]:
        subset = {
            key: {
                **a,
                "needs": {f: v for f, v in a["needs"].items() if f.startswith(prefix)},
            }
            for key, a in sorted(actions.items())
        }
        search = causal_order.Scheduler(initial, subset)
        order = search.solve()
        if not order:
            raise ValueError("inconsistent footprint model")
        covers, forced = search.forced(order)
        result[name] = {"forced": forced, "covers": covers}
    result.update(links=search.links, order=order, units=len(order), supplied_edges=0)
    return result


def replay(args, game, commands):
    """Use the independent ending oracle on a fixed intervention."""
    story, _ = plan_study.inputs(args.target, game)
    try:
        out = plan_study.invoke(
            [args.vm, "-m", "-p", "-w", "240", "-s", "1", story],
            "\n".join(commands) + "\n",
        )
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        return "error"
    return "won" if all(text in out for text in plan_study.ENDINGS[game]) else "miss"


def intervene(args, game, units, row):
    """Try each adjacent inversion once, holding all other inputs fixed."""
    data = row["commands"]
    marks = dict(row["milestones"])
    outcomes = []
    for a, b in pairwise(units):
        start, mid, end = marks[a], marks[b], marks[b + "!"]
        if end == len(data):
            continue
        probe = data[:start] + data[mid:end] + data[start:mid] + data[end:]
        status = "identical" if probe == data else replay(args, game, probe)
        outcomes.append([a, b, status])
    return outcomes


def generate(args, game):
    """Reassemble the plan from abstract schedules before scoring interventions."""
    plan, pieces, contracts, row = extract(args.solver, args.target, game, args.output)
    audit = {}
    for name, units in pieces.items():
        result = schedule(contracts[name])
        order = result["order"]
        plan[name] = [op for key in order for op in units[key]]
        result["moved"] = sum(a != b for a, b in zip(order, units, strict=True))
        result["contracts"] = contracts[name]
        result["operations"] = units
        audit[name] = result
    path = args.output / (game + ".json")
    path.write_text(json.dumps(plan, sort_keys=True), encoding="utf8")
    story, guide = plan_study.inputs(args.target, game)
    solved = json.loads(
        plan_study.invoke(
            [args.solver, story, "--" + game, guide, "1", "--plan=" + str(path)]
        )
    )
    if not solved["solved"] or replay(args, game, solved["commands"]) != "won":
        raise ValueError("schedule failed independent replay")
    for name, units in pieces.items():
        audit[name]["swaps"] = intervene(args, game, units, row)
    if args.relax:
        relax(args, game, plan, audit)
    return audit


def matching(scope):
    """Earliest finishing disjoint swaps maximize cardinality on a chain."""
    units = scope["operations"]
    valid = {(a, b) for a, b, status in scope["swaps"] if status == "won"}
    chosen = []
    for i, pair in enumerate(pairwise(scope["order"])):
        if chosen and chosen[-1] + 1 == i:
            continue
        if pair in valid and all(
            len(units[k]) == 1 and units[k][0].keys() & {"command", "route"}
            for k in pair
        ):
            chosen.append(i)
    return chosen


def relax(args, game, plan, audit):
    """Validate composed swaps with both interpreters, bisecting conflicts."""
    path = args.output / (game + ".json")
    story, guide = plan_study.inputs(args.target, game)
    cmd = [args.solver, story, "--" + game, guide, "1", "--plan=" + str(path)]

    def attempt(scope, order, indices):
        trial = order.copy()
        for i in indices:
            trial[i], trial[i + 1] = trial[i + 1], trial[i]
        plan[scope] = [op for key in trial for op in audit[scope]["operations"][key]]
        path.write_text(json.dumps(plan, sort_keys=True), encoding="utf8")
        try:
            row = json.loads(plan_study.invoke(cmd))
            if row["solved"] and replay(args, game, row["commands"]) == "won":
                return trial
        except subprocess.CalledProcessError:
            pass
        if len(indices) == 1:
            return order
        mid = len(indices) // 2
        left = attempt(scope, order, indices[:mid])
        return attempt(scope, left, indices[mid:])

    for name, scope in audit.items():
        indices = matching(scope)
        order = scope["order"]
        relaxed = attempt(name, order, indices) if indices else order
        scope["relaxed"] = relaxed
        plan[name] = [op for key in relaxed for op in scope["operations"][key]]
    path.write_text(json.dumps(plan, sort_keys=True), encoding="utf8")


def main():
    """Compile once and preserve all causal witnesses alongside the generated plans."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--relax", action="store_true")
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    args = parser.parse_args()
    args.output.mkdir(parents=True, mode=0o700)
    report = {"experiment": "relaxed" if args.relax else "order", "games": {}}
    for game in tqdm(plan_study.ENDINGS, unit="story"):
        report["games"][game] = generate(args, game)
    (args.output / "audit.json").write_text(
        json.dumps(report, sort_keys=True), encoding="utf8"
    )


if __name__ == "__main__":
    main()

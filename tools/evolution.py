"""Freeze assisted Planetfall genomes and verify search results independently."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from importlib.metadata import version
import json
from pathlib import Path
from random import Random

from tqdm import tqdm
from stoneburner import exact_plan

from tools import (
    budget_score,
    endings,
    repair_study,
    model,
    order_ir,
    panel,
    plan_study,
    puzzle_study,
    room_history,
)

CUTS = (0, 6, 11, 22, 26, 33, 56, 70, 83, 90, 97, 107, 110, 124, 131)


def fact(fields, key, value):
    """Compile a field comparison to a masked byte or a big-endian word."""
    field = fields[key]
    mask = field.get("mask", 255 if field["width"] == 1 else 65535)
    return [field["address"], mask, mask if value and "mask" in field else value]


def genes(turns, fields):
    """Keep local object writes and selected state changes as assisted contracts."""
    interactions = room_history.extract(turns, 113)
    commands = iter(
        t
        for t in turns
        if t["command"] and t["command"] not in room_history.COMPASS | {"wait"}
    )
    result = []
    for room, cmd, event in interactions:
        before, after = [], []
        if event:
            after.append(fact(fields, *event))
        else:
            turn = next(commands)
            if turn["command"] != cmd:
                raise ValueError("misaligned interaction")
            for key, old, new in model.deltas(turn):
                if (
                    key.startswith(("parent:", "attribute:"))
                    and key != "parent:31"
                    and not (key.startswith("attribute:") and key.endswith(":18"))
                ):
                    before.append(fact(fields, key, old))
                    after.append(fact(fields, key, new))
        result.append({"room": room, "command": cmd, "before": before, "after": after})
    if len(result) != CUTS[-1]:
        raise ValueError("expected pinned seed-one interaction inventory")
    return result


def contracts(turns, fields, steps):
    """Recover observed read conditions without storing turn or command indices."""
    addresses = order_ir.projection(fields, turns, {}, ())
    state = {k: v["initial"] for k, v in fields.items()}
    result = []
    waiting = False
    for turn in turns:
        cmd = turn["command"]
        if cmd and cmd not in room_history.COMPASS and not (cmd == "wait" and waiting):
            step = steps[len(result)]
            if (step["command"] or "wait") != cmd:
                raise ValueError("wrong read contract")
            reads, _ = order_ir.transition([turn], addresses)
            guards = {tuple(g) for g in step["before"]}
            for key in reads:
                if (
                    key.startswith(("parent:", "attribute:"))
                    and key not in ("parent:31", "parent:52")
                    and not (key.startswith("attribute:") and key.endswith(":18"))
                ):
                    guards.add(tuple(fact(fields, key, state[key])))
            result.append(step | {"before": sorted(guards)})
            if len(result) == len(steps):
                break
        waiting = cmd == "wait"
        state.update((k, v) for k, _, v in model.deltas(turn))
    return result


def directions(graph):
    """Preserve alternative commands and conditional destinations."""
    edges = []
    for edge in graph["edges"]:
        if "directions" in edge:
            names = edge["directions"]
            cmd = next((w for w in names if w in room_history.COMPASS), names[0])
            edges.append((edge["object"], edge["to"], cmd))
    return edges


def compile_tasks(args):
    """Create physically separate ordered, shuffled block and atomic inputs."""
    fields, ir, graph, goal, _, origin = room_history.lift(args)
    story, guide = plan_study.inputs(args.target, "planetfall")
    row = json.loads(
        plan_study.invoke([args.solver, story, "--planetfall", guide, "1"])
    )
    turns = panel.trace_report(args.solver, story, 1, row["commands"], ["--accesses"])[
        "turns"
    ]
    steps = genes(turns, fields)
    flags = {g["field"]: 1 for g in goal["guards"] if g["field"].startswith("global:")}
    suffix = endings.suffix(ir, fields, flags | {"global:174": 0, "parent:52": origin})
    common = {
        "story": ir["story_sha256"],
        "seed": 1,
        "ending": 78302,
        "finish": origin,
        "suffix": suffix,
        "edges": directions(graph),
        "goals": [fact(fields, k, v) for k, v in flags.items()],
    }
    freeze(args, common, steps, contracts(turns, fields, steps))


def freeze(args, common, steps, enriched):
    """Erase reference positions before exporting either shuffled arm."""
    blocks = [steps[a:b] for a, b in zip(CUTS, CUTS[1:])]
    for stage, groups in (
        ("A", blocks),
        ("B", blocks.copy()),
        ("C", [[s] for s in steps]),
        ("reads", [[s] for s in enriched]),
    ):
        if stage != "A":
            Random(args.shuffle).shuffle(groups)
        task = common | {"ordered": stage == "A", "blocks": groups}
        (args.output / f"{stage}.json").write_text(json.dumps(task), encoding="utf8")


STAGES = ("A", "B", "C", "reads")
METRICS = {
    "solved": "max",
    "length": "min",
    "probes": "min",
    "joint": "max",
    "completed": "max",
}


def measure(args, stage, policy, seed):
    """Validate all wins against a second interpreter."""
    cmd = [
        args.solver,
        args.target / "planetfall.z3",
        "--evolve",
        args.output / f"{stage}.json",
        policy,
        str(args.budget),
        str(seed),
    ]
    row = json.loads(plan_study.invoke(cmd))
    if row["win"] and not puzzle_study.ending(args, "planetfall", 1, row["commands"]):
        raise ValueError("unconfirmed ending")
    if row["probes"] > args.budget:
        raise ValueError("probe budget exceeded")
    row.update(
        solved=int(row["win"]), length=len(row["commands"]) if row["win"] else None
    )
    return row


def compare(args):
    """Freeze paired tasks with the story as the single sampling unit."""
    story = args.target / "planetfall.z3"
    files = [
        story,
        args.vm,
        args.solver,
        Path(__file__),
        *(args.output / f"{stage}.json" for stage in STAGES),
    ]
    inputs = {str(f): repair_study.digest(f) for f in files}
    cases = {
        f"{stage}-{seed}": (stage, seed) for seed in args.seeds for stage in STAGES
    }
    plan = exact_plan(
        cases,
        METRICS,
        roles={"joint": "diagnostic", "completed": "diagnostic"},
        paired={"length": "solved"},
        censored=True,
    )
    plan.update(
        project="invisisolver",
        scope="development",
        budget=1,
        units=[inputs[str(story)]],
        gates=["replay"],
        policies=["random", "genetic"],
        stories=dict.fromkeys(cases, inputs[str(story)]),
    )
    plan["protocol"].update(
        inputs=inputs,
        probes=args.budget,
        pystoneburner=version("pystoneburner"),
        cases=cases,
    )
    results = {}

    def evaluate(key, arm):
        if arm not in results:
            with ThreadPoolExecutor(max_workers=args.jobs) as worker:
                futures = {
                    k: worker.submit(measure, args, stage, arm, seed)
                    for k, (stage, seed) in cases.items()
                }
                results[arm] = {
                    k: f.result()
                    for k, f in tqdm(futures.items(), desc=arm, unit="run")
                }
        return results[arm][key]

    return budget_score.score_pair(
        args.output / "study", plan, evaluate, cases=cases, metrics=METRICS
    )


def main(argv=None):
    """Generate private tasks or run a fixed work comparison."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    parser.add_argument("--shuffle", type=int, default=1)
    parser.add_argument("--budget", type=int, default=50000)
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--compile", action="store_true")
    action.add_argument("--study", action="store_true")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--seeds", nargs="+", type=int, default=[1, 2, 3])
    args = parser.parse_args(argv)
    args.seed = 1
    if args.compile:
        args.output.mkdir(parents=True, exist_ok=True)
        compile_tasks(args)
        return
    if args.study:
        print(json.dumps(compare(args)))
        return
    for stage in tqdm(STAGES, unit="stage"):
        for policy in ("fixed", "random", "genetic"):
            row = measure(args, stage, policy, args.seeds[0])
            (args.output / f"{stage}-{policy}.json").write_text(
                json.dumps(row), encoding="utf8"
            )
            print(stage, policy, len(row.pop("commands")), row, flush=True)


if __name__ == "__main__":
    main()

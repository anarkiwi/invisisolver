"""Measure the effect of withholding one operator from an assisted model."""

import argparse
from collections import Counter
from functools import cache
import json
from pathlib import Path
import re
import subprocess
from tempfile import NamedTemporaryFile

from tools import (
    ablation,
    demands,
    gaps,
    object_repair,
    panel,
    repair_study,
    routes,
    suspended,
)
from tools.world import inventory


def remove(model, index):
    """Project the order onto surviving operators and erase fixture metadata."""
    rules = model["rules"]
    parents = rules[index]["requires"]

    def remap(rule):
        before = set(rule["requires"])
        if index in before:
            before.remove(index)
            before.update(parents)
        i = rule["id"]
        return dict(
            rule, id=i - (i > index), requires=sorted(p - (p > index) for p in before)
        )

    return {
        **{key: model[key] for key in ("story", "goal", "seed")},
        "rules": [remap(r) for r in rules if r["id"] != index],
    }


def schedule(args, model, goal, limit):
    """Keep search exhaustion, missing producers and work censorship separate."""
    with NamedTemporaryFile(dir=args.out) as fixture:
        fixture.write(json.dumps(dict(model, trial_limit=limit)).encode())
        fixture.flush()
        result = subprocess.run(
            [
                args.solver,
                args.story,
                "--regress",
                goal,
                fixture.name,
                str(model["seed"]),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
    if not result.returncode:
        report = json.loads(result.stdout)
        return report["commands"], report["trials"], {"depth": len(report["commands"])}
    err = result.stderr
    if re.search(r"^Error: no producer of parent\(\d+\)=\d+$", err, re.M):
        return [], 0, {"stop": "missing_producer", "depth": 0}
    match = re.search(
        r"^trials (\d+) depth (\d+)\nError: (no schedule|trial limit)\s*\Z", err, re.M
    )
    if not match:
        result.check_returncode()
    trials, depth, stop = match.groups()
    info = {"stop": stop, "depth": int(depth)}
    if blocked := re.search(r"^blocked (.+)$", err, re.M):
        info["blocked"] = json.loads(blocked[1])
    return [], int(trials), info


@cache
def reset_slice(solver, story):
    """Reuse the story's symbolic reset handler across physical schedules."""
    names, compiler = suspended.lift(solver, story)
    return names, compiler, suspended.requirements(compiler)["global:129"]


@cache
def complete(solver, story, seed, commands):
    """Finish the physical objective from a fresh replay of this schedule."""
    names, compiler, verb = reset_slice(solver, story)
    turns = panel.replay_trace(solver, story, seed, commands)
    buttons = suspended.reset(compiler, story.read_bytes(), turns, verb)
    return [f"iris,press {names[str(b)].lower()} circle" for b in buttons]


def topology(args):
    """Decode static exits from the release grammar without a demonstration."""
    ir = json.loads(
        subprocess.check_output([args.solver, args.story, "--ir", "--handlers"])
    )
    return (
        routes.topology(
            inventory(args.story.read_bytes()), ir["grammar"]["directions"]
        ),
        ir,
    )


def score(args, game, model, task, stage):
    """Count an assisted solve only after independent ending and score checks."""
    goal, limit = task
    seed = model["seed"]
    commands, trials, info = schedule(args, model, goal, limit)
    solved = False
    if commands:
        if game == suspended.DIGEST:
            commands.extend(complete(args.solver, args.story, seed, tuple(commands)))
        solved, _ = repair_study.replay(
            args.vm, args.story, seed, commands, repair_study.markers(game)
        )
        info["stop"] = "win" if solved else "replay_failed"
    inserted = int(stage in ("inserted", "object"))
    return {
        "solved": int(solved),
        "commands": commands,
        "length": len(commands) if solved else None,
        "executed": trials,
        "learned": len(model["rules"]) - inserted,
        "restored": inserted,
        "edges": sum(len(r["requires"]) for r in model["rules"]),
        "diagnostics": dict(info, stage=stage),
    }


def evaluator(args, game, full, tasks):
    """Only the evaluator sees rule IDs, deleted content and measured controls."""

    @cache
    def boot(seed):
        turns = panel.replay_trace(args.solver, args.story, seed, [])
        return demands.initial(args.story, turns)

    @cache
    def world(seed):
        return {
            obj: value for (obj, field, _), value in boot(seed).items() if field == 4
        }

    @cache
    def lift():
        return topology(args)

    @cache
    def control(seed):
        model = dict(full, seed=seed)
        task = tasks[seed]
        row = score(args, game, model, task, "intact")
        if not row["solved"] or row["executed"] != task[1]:
            raise ValueError("intact model did not reproduce the reference")
        empty = dict(model, rules=[])
        negative = score(args, game, empty, task, "empty")
        if (
            negative["solved"]
            or gaps.recover(empty, world(seed), lift()[0])[1] != "no_gap"
        ):
            raise ValueError("empty model acquired a solution")
        if gaps.recover(model, world(seed), lift()[0])[1] == "inserted":
            raise ValueError("spurious insertion in intact model")
        row["diagnostics"]["empty"] = negative["diagnostics"]
        return row

    @cache
    def dropped(seed, index):
        model = dict(remove(full, index), seed=seed)
        return score(args, game, model, tasks[seed], "removed")

    def compare(policy, case):
        seed, index = case
        if policy == "reference":
            return control(seed)
        row = dropped(seed, index)
        if policy == "drop":
            return row
        stage = "already_solved"
        if not row["solved"]:
            model = dict(remove(full, index), seed=seed)
            candidate, stage = gaps.recover(model, world(seed), lift()[0])
            if stage == "inserted":
                return score(args, game, candidate, tasks[seed], stage)
            if args.objects:
                blocked = row["diagnostics"].get("blocked", [])
                candidate, report = object_repair.recover(
                    model, boot(seed), blocked, args.story, lift()[1]
                )
                if candidate is not None:
                    row = score(args, game, candidate, tasks[seed], "object")
                    stage = "object"
                return dict(
                    row,
                    diagnostics=dict(row["diagnostics"], stage=stage, repair=report),
                )
        return dict(row, diagnostics=dict(row["diagnostics"], stage=stage))

    def evaluate(policy, case):
        row = compare(policy, case)
        rule = full["rules"][case[1]]
        info = dict(row["diagnostics"], withheld=kind(rule))
        return dict(row, diagnostics=info)

    return evaluate


def panel_tasks(game, full, after):
    """Use the verified goal and original trial count for every release seed."""
    tasks = {}
    for seed in repair_study.seeds(game):
        row = after[f"seed-{seed}"]
        if not row["solved"]:
            raise ValueError("unverified panel solve")
        goal = row["diagnostics"]["goal"] if game == suspended.DIGEST else full["goal"]
        tasks[seed] = [goal, row["executed"]]
    return tasks


def experiment(args):
    """Freeze every removal and each intact schedule's trial count before execution."""
    frozen = repair_study.inputs(args, objects=args.objects)
    game = frozen["story"]
    full = json.loads(args.model.read_bytes())
    full.pop("diagnostics", None)
    rules = full["rules"]
    if not rules or [r["id"] for r in rules] != list(range(len(rules))):
        raise ValueError("expected dense ordered rule IDs")
    after = json.loads(args.evidence.read_bytes())["native"]["after"]
    tasks = panel_tasks(game, full, after)
    frozen["tasks"] = {str(seed): task for seed, task in tasks.items()}
    cases = {f"s{seed}-r{i}": [seed, i] for seed in tasks for i in range(len(rules))}
    return ablation.run_cases(
        args.out, frozen, cases, evaluator(args, game, full, tasks)
    )


def kind(rule):
    """Label the withheld rule for reporting after the candidate has run."""
    if rule["goal"]:
        return "terminal"
    actors = {a for a, _ in rule["locations"]}
    if rule["arrival"] or any(
        e["field"] == 4 and e["object"] in actors for e in rule["changes"]
    ):
        return "movement"
    return "object" if rule["changes"] else "opaque"


def summary(out, result):
    """Separate unnecessary rules from repaired losses and bounded misses."""
    after = json.loads((out / "recover/evidence.json").read_bytes())["native"]["after"]
    counts = Counter(
        (r["diagnostics"]["stage"], r["diagnostics"]["stop"]) for r in after.values()
    )
    unresolved = Counter(
        r["diagnostics"]["withheld"] for r in after.values() if not r["solved"]
    )
    return {
        "unresolved": dict(unresolved),
        "study": result["study"],
        "cases": len(after),
        "decisions": {k: v["decision"] for k, v in result["arms"].items()},
        "counts": {f"{a}/{b}": n for (a, b), n in sorted(counts.items())},
    }


def panel_parser(description):
    """Common inputs for operator and action class comparisons."""
    parser = argparse.ArgumentParser(description=description)
    for key in ("out", "story", "model", "evidence"):
        parser.add_argument(key, type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    return parser


def main(argv=None):
    """Read one release's panel model and independently verified seed evidence."""
    parser = panel_parser(__doc__)
    parser.add_argument(
        "--objects",
        action="store_true",
        help="recover missing object effects after travel",
    )
    args = parser.parse_args(argv)
    print(json.dumps(summary(args.out, experiment(args))))


if __name__ == "__main__":
    main()

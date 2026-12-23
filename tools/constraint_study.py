"""Measure demonstration ordering required by the assisted development panel."""

import argparse
from functools import partial
import json
from pathlib import Path
import subprocess
import sys

import networkx as nx

from tools import ablation, constraints, repair_study, suspended
from tools.endings import PANEL


def variants(args, seed):
    """Prepare three models with identical action and effect inventories."""
    full = json.loads(args.model.read_text(encoding="utf8"))
    state = constraints.boot(args.solver, args.story, seed)
    training = full
    if args.pairs:
        rows = json.loads(args.pairs.read_text(encoding="utf8"))
        training = constraints.relax(
            full, [(r["from"], r["to"]) for r in rows if r["won"] and r["consistent"]]
        )
    reduced, reasons = constraints.ablate(training, state)
    derived = constraints.recover(reduced, state)
    return {"reference": full, "drop": reduced, "recover": derived}, reasons


def execute(args, fixture, seed):
    """Distinguish an exhausted native schedule from an evaluator error."""
    if repair_study.digest(args.story) == suspended.DIGEST:
        cmd = ["tools.suspended", fixture, "--story", args.story, "--seed", str(seed)]
    else:
        cmd = ["tools.panel", args.story, fixture]
    result = subprocess.run(
        [sys.executable, "-m", *cmd, "--solver", args.solver],
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode and "Error: no schedule" in result.stderr.splitlines():
        return {
            "commands": [],
            "trials": None,
            "stop": "no schedule",
            "progress": result.stderr.split("Traceback")[0].splitlines()[-3:],
        }
    result.check_returncode()
    return json.loads(result.stdout)


def evaluate(args, policy, seed):
    """Count only supplied prerequisites and retain the inferred evidence."""
    models, reasons = variants(args, seed)
    model = models[policy]
    supplied = models["drop"] if policy == "recover" else model
    order = constraints.graph(model["rules"])
    path = args.out / f"{policy}-{seed}.rules"
    path.write_text(json.dumps(model), encoding="utf8")
    result = execute(args, path, seed)
    commands = result.pop("commands")
    markers = PANEL.get(repair_study.digest(args.story))
    won = False
    if commands:
        extra = [markers[1:]] if markers else []
        won, result["ending"] = repair_study.replay(
            args.vm, args.story, seed, commands, *extra
        )
    result.update(
        chain=nx.dag_longest_path_length(order) + 1,
        expanded_edges=len(order.edges),
        ordered_pairs=len(nx.transitive_closure_dag(order).edges),
        reasons=[[a, b, v] for (a, b), v in sorted(reasons.items())],
    )
    count = len(constraints.graph(supplied["rules"]).edges)
    return {
        "solved": int(won),
        "commands": commands,
        "length": len(commands) if won else None,
        "executed": result["trials"],
        "learned": len(model["rules"]),
        "edges": count,
        "restored": len(order.edges) - count,
        "diagnostics": result,
    }


def main(argv=None):
    """Freeze a single release and its supplied model per ledger."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("story", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--pairs", type=Path)
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    args = parser.parse_args(argv)
    frozen = {
        k: repair_study.digest(v)
        for k, v in vars(args).items()
        if k != "out" and v is not None
    }
    frozen["target"] = "edges"
    frozen["sources"] = {
        p.name: repair_study.digest(p)
        for p in Path(__file__).parent.glob("*.py")
        if not p.name.startswith("test_")
    }
    seeds = [1, 2, 3, 42] if frozen["story"] == suspended.DIGEST else [1]
    print(json.dumps(ablation.run(args.out, frozen, seeds, partial(evaluate, args))))


if __name__ == "__main__":
    main()

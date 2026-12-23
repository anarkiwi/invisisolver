"""Measure demonstration ordering required by the assisted development panel."""

import argparse
from functools import cache, partial
import json
from pathlib import Path
import subprocess
import sys

import networkx as nx

from tools import ablation, constraints, repair_study, suspended


def evaluator(args, game):
    """Keep boot-dependent models private to one frozen study."""

    @cache
    def inputs():
        full = json.loads(args.model.read_bytes())
        if not args.pairs:
            return full, full
        pairs = [
            (r["from"], r["to"])
            for r in json.loads(args.pairs.read_bytes())
            if r["won"] and r["consistent"]
        ]
        return full, constraints.relax(full, pairs) if pairs else full

    @cache
    def variants(seed):
        full, training = inputs()
        state = constraints.boot(args.solver, args.story, seed)
        reduced, reasons = constraints.ablate(training, state)
        derived = constraints.recover(reduced, state)
        models = {"reference": full, "drop": reduced, "recover": derived}
        return models, [[a, b, v] for (a, b), v in sorted(reasons.items())]

    return partial(evaluate, args, game, variants)


def execute(args, fixture, seed, goal, game):
    """Distinguish an exhausted native schedule from an evaluator error."""
    if game == suspended.DIGEST:
        cmd = [
            sys.executable,
            "-m",
            "tools.suspended",
            fixture,
            "--story",
            args.story,
            "--seed",
            str(seed),
            "--solver",
            args.solver,
        ]
    else:
        cmd = [args.solver, args.story, "--regress", goal, fixture, str(seed)]
    result = subprocess.run(cmd, text=True, capture_output=True, check=False)
    if result.returncode and "Error: no schedule" in result.stderr.splitlines():
        return {
            "commands": [],
            "trials": None,
            "stop": "no schedule",
            "progress": result.stderr.split("Traceback")[0].splitlines()[-3:],
        }
    result.check_returncode()
    return json.loads(result.stdout)


def evaluate(args, game, variants, policy, seed):
    """Count only supplied prerequisites and retain the inferred evidence."""
    models, reasons = variants(seed)
    model = models[policy]
    order = constraints.graph(model["rules"])
    path = args.out / f"{policy}-{seed}.rules"
    path.write_text(json.dumps(model), encoding="utf8")
    result = execute(args, path, seed, model["goal"], game)
    commands = result.pop("commands")
    won = False
    if commands:
        won, result["ending"] = repair_study.replay(
            args.vm, args.story, seed, commands, repair_study.markers(game)
        )
    result.update(
        chain=nx.dag_longest_path_length(order) + 1,
        expanded_edges=len(order.edges),
        ordered_pairs=constraints.ordered_pairs(order),
        reasons=reasons,
    )
    count = (
        sum(len(r["requires"]) for r in models["drop"]["rules"])
        if policy == "recover"
        else len(order.edges)
    )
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
    frozen = repair_study.inputs(args, target="edges")
    game = frozen["story"]
    print(
        json.dumps(
            ablation.run(
                args.out, frozen, repair_study.seeds(game), evaluator(args, game)
            )
        )
    )


if __name__ == "__main__":
    main()

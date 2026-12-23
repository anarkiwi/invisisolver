"""Time paired native regressions against a frozen recovered panel."""

import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
from time import perf_counter_ns

from tqdm import tqdm

GAMES = ("zork1", "planetfall", "suspended")
COUNTERS = ("vm_calls", "cache_hits", "cache_bytes")


def _run(solver, task):
    start = perf_counter_ns()
    result = subprocess.run([solver, *task], capture_output=True, check=True)
    elapsed = perf_counter_ns() - start
    report = json.loads(result.stdout)
    counters = {key: report.pop(key) for key in COUNTERS if key in report}
    return elapsed, report, counters


def _task(args, game):
    folder = args.panel / game
    rules = folder / "recover.rules"
    model = json.loads(rules.read_bytes())
    evidence = json.loads((folder / "recover/evidence.json").read_bytes())
    row = evidence["native"]["after"]["seed-1"]
    goal = row["diagnostics"].get("goal", model["goal"])
    task = (args.stories / f"{game}.z3", "--regress", goal, rules, "1")
    return task, row["executed"]


def _case(args, game, progress):
    task, expected = _task(args, game)
    solvers = {"baseline": args.baseline_solver, "candidate": args.solver}
    times = {name: [] for name in solvers}
    reference = None
    counters = {}
    for repeat in range(args.repeats):
        for name in (reversed(solvers) if repeat % 2 else solvers):
            progress.set_description(f"{game} {name}")
            elapsed, report, counts = _run(solvers[name], task)
            times[name].append(elapsed)
            if name == "candidate":
                counters = counts
            if reference is None:
                reference = report
                if report["trials"] != expected:
                    raise ValueError(
                        f"{game} baseline trials differ from panel evidence"
                    )
            elif report != reference:
                diff = sorted(
                    k
                    for k in report.keys() | reference.keys()
                    if k not in report
                    or k not in reference
                    or report[k] != reference[k]
                )
                raise ValueError(f"{game} {name} repeat {repeat+1} differs in {diff}")
            progress.update()
    return {
        "trials": reference["trials"],
        "commands": len(reference["commands"]),
        "median_ms": {name: median(samples) / 1e6 for name, samples in times.items()},
        "samples_ns": times,
        **counters,
    }


def main(argv=None):
    """Emit timing data only after validating the entire panel."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("panel", type=Path)
    parser.add_argument("--baseline-solver", type=Path, required=True)
    parser.add_argument("--solver", type=Path, required=True)
    parser.add_argument("--stories", type=Path, default=Path("target"))
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args(argv)
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    with tqdm(total=2 * len(GAMES) * args.repeats, unit="run") as progress:
        results = {game: _case(args, game, progress) for game in GAMES}
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()

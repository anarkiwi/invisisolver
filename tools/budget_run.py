"""Freeze native inputs and run one independent timed process per arm and story."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess

from tqdm import tqdm

GAMES = ("planetfall", "zork1", "suspended")
ARMS = ("forward", "bidirectional")


def digest(path):
    """Fingerprint actual command order, code and stories before scheduling."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(args):
    """Resume only completed trials belonging to the same frozen experiment."""
    args.study.mkdir(parents=True, exist_ok=True)
    inputs = [args.solver, Path(__file__)]
    for game in GAMES:
        inputs.extend([args.target / f"{game}.z3", args.models / f"{game}.json"])
    manifest = {
        "arms": list(ARMS),
        "games": list(GAMES),
        "seconds": args.seconds,
        "seed": 1,
        "inputs": {str(p): digest(p) for p in inputs},
    }
    path = args.study / "manifest.json"
    if path.exists() and json.loads(path.read_bytes()) != manifest:
        raise ValueError("changed search inputs")
    path.write_text(json.dumps(manifest, indent=2), encoding="utf8")
    for arm in ARMS:
        (args.study / arm).mkdir(exist_ok=True)

    def trial(pair):
        game, arm = pair
        out = args.study / arm / f"{game}.json"
        if not out.exists():
            result = subprocess.run(
                [
                    args.solver,
                    args.target / f"{game}.z3",
                    "--budget-search",
                    args.models / f"{game}.json",
                    arm,
                    str(args.seconds),
                    str(manifest["seed"]),
                ],
                stdout=subprocess.PIPE,
                timeout=args.seconds + 60,
                check=True,
            )
            json.loads(result.stdout)
            temporary = out.with_suffix(".tmp")
            temporary.write_bytes(result.stdout)
            temporary.replace(out)

    cases = list(product(GAMES, ARMS))
    with ThreadPoolExecutor(max_workers=len(cases)) as executor:
        list(tqdm(executor.map(trial, cases), total=len(cases), unit="search"))


def main(argv=None):
    """Search without opening any solution fixture."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("models", type=Path)
    parser.add_argument("--seconds", type=int, default=300)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    run(parser.parse_args(argv))


if __name__ == "__main__":
    main()

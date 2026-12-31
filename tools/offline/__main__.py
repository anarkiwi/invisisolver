"""Compile raw V3 IR and ask Z3 for a sequence of dictionary tokens."""

import argparse
import json
from pathlib import Path
import sys

from .model import Program


def main():
    """All command choices are Z3 variables. Replay is a separate check."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ir", type=Path)
    parser.add_argument("ending", type=Path)
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--steps", type=int, required=True)
    parser.add_argument("--timeout-ms", type=int, required=True)
    args = parser.parse_args()
    if args.timeout_ms <= 0 or not 0 < args.steps < 2**32 or not 0 < args.seed < 2**32:
        parser.error("expected a positive timeout, u32 step bound and nonzero u32 seed")
    ir, end = (json.loads(path.read_text()) for path in (args.ir, args.ending))
    program = Program(ir, end, args.seed)
    program.compile()
    print("Checking bounded reachability in Z3", file=sys.stderr, flush=True)
    result = program.query(args.timeout_ms, args.steps)
    print(
        json.dumps(
            {
                "seed": args.seed,
                "stats": program.stats,
                "excluded": sorted(program.excluded),
                **result,
            }
        )
    )
    if result["status"] != "sat":
        raise SystemExit(1)


if __name__ == "__main__":
    main()

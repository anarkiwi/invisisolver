"""Find one new direct deposit and verify it by replay from boot."""

import argparse
from dataclasses import asdict
import json
from pathlib import Path
import subprocess

from .collection import recover
from .model import Program
from .transfer import Projection, solve


def oracle(ending, goal, actor, item):
    """Require the counted item to move from the actor to the recovered holder."""
    held = f"in=#{item}:#{actor}"
    deposited = {"all": [f"in=#{item}:#{goal.holder}", f"set=#{item},{goal.bit}"]}
    return {
        **ending,
        "version": 2,
        "milestones": [
            {"id": "held", "reach": held},
            {
                "id": "deposit",
                "reach": deposited,
                "before": held,
                "after": ["held"],
                "strict": True,
            },
        ],
        "require": ["deposit"],
        "win": deposited,
    }


def search(args):
    """Build the IR projection, then check only the returned model in a fresh VM."""
    ending = json.loads(args.ending.read_text())
    ir = json.loads(args.ir.read_text())
    program = Program(ir, ending, args.seed)
    goal = recover(ir, program.score)
    executable = [args.solver, args.story]
    links = subprocess.run(
        [*executable, "--interactions", args.ir], stdout=subprocess.PIPE, check=True
    )
    program.compile()
    world = Projection(ir, json.loads(links.stdout), program.prompt_memory(args.steps))
    targets, actions = world.regress(goal)
    result = {
        "collection": asdict(goal),
        "candidates": len(targets),
        "actions": len(actions),
        "bound": args.turns,
    }
    plan = solve(world.initial, targets, actions, args.turns)
    if not plan:
        return {**result, "status": "bounded-unsat"}
    item = plan[-1].effect[0][1]
    check = oracle(ending, goal, world.actor, item)
    return {
        **result,
        "item": item,
        "plan": [asdict(a) for a in plan],
        **_replay(args, plan, check),
    }


def _replay(args, plan, predicate):
    run = {"seed": args.seed, "inputs": [step.text for step in plan]}
    args.output.mkdir(parents=True, exist_ok=True)
    check = args.output / "deposit-oracle.json"
    check.write_text(json.dumps(predicate))
    replay = args.output / "deposit-run.json"
    replay.write_text(json.dumps(run))
    verdict = subprocess.run(
        [args.solver, args.story, "--oracle", check, replay],
        stdout=subprocess.PIPE,
        check=False,
    )
    report = json.loads(verdict.stdout)
    passed = (
        verdict.returncode == 0 and report["passed"] and not report["death_banners"]
    )
    return {
        "status": "verified" if passed else "rejected",
        "replay": report,
    }


def main():
    """Run an experimental one-deposit query."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ir", "ending", "story", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    for name in ("seed", "steps", "turns"):
        parser.add_argument(f"--{name}", type=int, required=True)
    args = parser.parse_args()
    if not (0 < args.seed < 2**32 and 0 < args.steps < 2**32 and args.turns > 0):
        parser.error(
            "expected positive u32 seed, boot step bound and positive turn bound"
        )
    result = search(args)
    print(json.dumps(result))
    if result["status"] != "verified":
        raise SystemExit(1)


if __name__ == "__main__":
    main()

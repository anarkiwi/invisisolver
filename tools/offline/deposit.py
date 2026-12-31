"""Plan simultaneous V3 collection deposits and verify the inputs from boot."""

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import subprocess

from .collection import recover
from .model import Program
from .burden import unload
from .transfer import Projection
from .planning import solve
from .refinement import schedule, random_sites, idle_action
from .patrol import cycles, separation


def multiple(ending, goal, actor, items):
    """Check original membership, possession, and all final parents together."""
    if not items or len(set(items)) != len(items):
        raise ValueError("expected distinct items")
    milestones, required, final = [], [], []
    for index, item in enumerate(items):
        suffix = str(index) if len(items) > 1 else ""
        held = f"in=#{item}:#{actor}"
        deposited = {"all": [f"in=#{item}:#{goal.holder}", f"set=#{item},{goal.bit}"]}
        milestones.extend(
            [
                {"id": "held" + suffix, "reach": held},
                {
                    "id": "deposit" + suffix,
                    "reach": deposited,
                    "before": held,
                    "after": ["held" + suffix],
                    "strict": True,
                },
            ]
        )
        final.append(deposited)
        required.append("deposit" + suffix)
    return {
        **ending,
        "version": 2,
        "milestones": milestones,
        "require": required,
        "win": final[0] if len(items) == 1 else {"all": final},
    }


def _atom(key, value, positive=True):
    match key:
        case ("global", var):
            atom = f"global:{var-16}={value}"
        case ("count_lt", actor, limit):
            atom = f"contents:#{actor}<{limit}"
            positive = positive == bool(value)
        case ("property", item, prop):
            atom = f"property:#{item}:{prop}={value}"
        case ("room",):
            atom = f"global:0={value}"
        case ("parent", item):
            atom = f"in=#{item}:#{value}" if value else f"out=#{item}"
        case ("flag", item, bit):
            atom = f"{'set' if value else 'clear'}=#{item},{bit}"
        case _:
            raise ValueError("unknown projected fact")
    return atom if positive else {"not": atom}


def trace(check, plan, actions, lit=None, sites=None):
    """Require one IR witness per input, allowing equivalent dispatch paths."""
    witnesses = []
    for turn, step in enumerate(plan, 1):
        current = {}
        if sites and step.pc in sites:
            check["milestones"].append(
                {
                    "id": f"draw-{turn}",
                    "reach": {
                        "all": [
                            f"turns={turn}",
                            {"any": [f"pc={pc:x}" for pc in sites[step.pc]]},
                            {"not": _atom(*step.effect)},
                        ]
                    },
                }
            )
        miss = step.omissions in (("random",), ("idle",))
        for index, action in enumerate([step] if miss else actions):
            if (action.text, action.effect, action.source) != (
                step.text,
                step.effect,
                step.source,
            ):
                continue
            name = f"turn-{turn}-{index}"
            current[name] = action.pc
            witness = {
                "id": name,
                "before": {
                    "all": [
                        (
                            f"global:{lit-16}!=0"
                            if guard.key[0] == "light"
                            else _atom(*guard)
                        )
                        for guard in action.requires
                        if guard.key[0] != "light" or action.effect[0] != ("room",)
                    ]
                },
                "reach": {"all": [_atom(*action.effect), f"pc={action.pc:x}"]},
                "rising": True,
            }
            if (
                lit
                and any(g.key[0] == "light" for g in action.requires)
                and action.effect[0] == ("room",)
            ):
                witness["reach"]["all"].append(f"global:{lit-16}!=0")
            if miss:
                witness["reach"]["all"].append(f"turns={turn}")
            if witnesses:
                witness.update(strict=True, after={"any": list(witnesses[-1])})
            check["milestones"].append(witness)
        witnesses.append(current)
    check["require"].append({"any": list(witnesses[-1])})
    return witnesses


def evidence(plan, witnesses, report):
    """Separate the model selection from the sites observed during replay."""
    for turn, (step, paths) in enumerate(zip(plan, witnesses), 1):
        fields = asdict(step)
        fields["model_pc"] = fields.pop("pc")
        fields["replayed_pcs"] = sorted(
            {pc for name, pc in paths.items() if report["met_at"].get(name) == turn}
        )
        yield fields


def search(args):
    """Build the IR projection, then check only the returned model in a fresh VM."""
    ending = json.loads(args.ending.read_text())
    ir = json.loads(args.ir.read_text())
    program = Program(ir, ending, args.seed)
    goal = recover(ir, program.score)
    links = subprocess.run(
        [args.solver, args.story, "--interactions", args.ir],
        stdout=subprocess.PIPE,
        check=True,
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
    result.update(requested=args.count, scope=vars(world.scope), partial=True)
    plan = solve(world.initial, targets, actions, args.turns, args.count, stats=result)
    if not plan:
        return {
            **result,
            "status": "over-budget" if "projected_turns" in result else "bounded-unsat",
        }
    items = sorted({a.effect[0][1] for a in plan if a.effect in targets})
    if len(items) < args.count:
        raise ValueError("insufficient direct deposit witnesses")
    if args.count == 1:
        result["item"] = items[0]
    verifier = Verifier(args, ir, world, actions)
    return {**result, "items": items, **verifier.verify(plan, ending, goal, items)}


@dataclass
class Verifier:
    """Validate a complete proposal and refine observed random branches."""

    args: argparse.Namespace
    ir: dict
    world: Projection
    actions: list

    def refine(self, plan, failed, sites):
        """Solve duration, load and separation constraints within the input budget."""
        more = schedule(self.args, self.ir, self.world, plan, failed, sites)
        if not more:
            return None
        candidate = plan[:failed] + more + plan[failed:]
        if hasattr(self.world, "remaining_capacity"):
            unload(
                self.world, candidate, failed + len(more), self.world.remaining_capacity
            )
        if len(candidate) > self.args.turns:
            return None
        delay = separation(
            candidate, cycles(self.ir, self.world.initial), self.args.turns
        )
        if delay:
            candidate[:0] = [idle_action(self.ir, candidate[0])] * delay
        return candidate

    def verify(self, plan, ending, goal, items):
        """Each refinement consumes at least one additional input."""
        sites = random_sites(self.ir)
        attempts = []
        while plan:
            check = multiple(ending, goal, self.world.actor, items)
            actions = list(dict.fromkeys(self.actions + plan))
            witnesses = trace(check, plan, actions, self.world.scope.lit_global, sites)
            replay = _replay(self.args, plan, check)
            rows = list(evidence(plan, witnesses, replay["replay"]))
            result = {"plan": rows, **replay, "attempts": attempts}
            failed = next(
                (i for i, row in enumerate(rows) if not row["replayed_pcs"]), None
            )
            attempts.append(
                {
                    "inputs": len(plan),
                    "unmatched": None if failed is None else failed + 1,
                }
            )
            if failed is None:
                return result
            result["status"] = "rejected"
            if replay["replay"]["met_at"].get(f"draw-{failed+1}") != failed + 1:
                return result
            plan = self.refine(plan, failed, sites)
        return result


def _replay(args, plan, predicate):
    run = {"seed": args.seed, "inputs": [step.text for step in plan]}
    args.output.mkdir(parents=True, exist_ok=True)
    check = args.output / "deposit-oracle.json"
    check.write_text(json.dumps(predicate))
    replay = args.output / "deposit-run.json"
    replay.write_text(json.dumps(run))
    verdict = subprocess.run(
        [args.solver, args.story, "--oracle", check, replay],
        capture_output=True,
        check=False,
    )
    if not verdict.stdout:
        raise RuntimeError(
            verdict.stderr.decode() or "VM could not replay the proposed input sequence"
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
    """Run an experimental collection query."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ir", "ending", "story", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    for name in ("seed", "steps", "turns"):
        parser.add_argument(f"--{name}", type=int, required=True)
    parser.add_argument("--count", type=int, default=1)
    args = parser.parse_args()
    if not (
        0 < args.seed < 2**32
        and 0 < args.steps < 2**32
        and args.turns > 0
        and args.count > 0
    ):
        parser.error(
            "expected positive u32 seed, boot step bound and positive turn and count bounds"
        )
    result = search(args)
    print(json.dumps(result))
    if result["status"] != "verified":
        raise SystemExit(1)


if __name__ == "__main__":
    main()

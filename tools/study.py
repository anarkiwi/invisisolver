"""Run paired V3 searches under a frozen Stoneburner development plan."""

import argparse
import json
import subprocess
from contextlib import closing
from pathlib import Path

from stoneburner import bundle, exact_bundle
from stoneburner.contract import decode, digest, encode
from stoneburner.ledger import Ledger
from tqdm import tqdm


def freeze(args):
    """Bind the executable, story images, case order and scoring rules."""
    cases = decode(args.suite.read_bytes())
    stories = {case["name"]: digest(Path(case["story"]).read_bytes()) for case in cases}
    if not cases or len(cases) != len(stories):
        raise ValueError("expected distinct named cases")
    if len(set(args.policies)) != len(args.policies):
        raise ValueError("expected distinct policies")
    roles = {
        "solved": "required",
        "length": "required",
        "executed": "required" if args.protect_work else "diagnostic",
    }
    return {
        "project": "invisisolver",
        "scope": "development",
        "budget": len(args.policies) - 1,
        "protocol": {
            "evaluator": digest(args.solver.read_bytes()),
            "adapter": "replayed-route/v1",
            "stoneburner_exact_v1": {
                "solved": "max",
                "length": "min",
                "executed": "min",
            },
            "stoneburner_paired_v1": {"length": "solved", "executed": "solved"},
        },
        "units": sorted(set(stories.values())),
        "stories": stories,
        "cases": cases,
        "policies": args.policies,
        "coordinates": [
            {"group": name, "key": key, "role": role}
            for name in stories
            for key, role in roles.items()
        ],
        "gates": ["replay"],
    }


def score(case, story, policy, arm):
    """Check a native replay result and return per-case measurements."""
    if (arm["story_sha256"], arm["seed"], arm["policy"]) != (
        story,
        case["seed"],
        policy,
    ) or not 1 <= arm["turns"] <= arm["executed"] <= case["budget"]:
        raise ValueError(f"wrong inputs or work count for {case['name']}")
    length = arm["verified_length"]
    if length is None:
        if arm["stop"] not in {"frontier", "depth", "budget"} or arm["results"]:
            raise ValueError("inconsistent miss")
        return {"solved": 0, "length": 0, "executed": arm["executed"]}
    (hit,) = arm["results"]
    if (
        arm["stop"] != "goal"
        or not hit["hit"]
        or not 1 <= length == len(hit["commands"]) <= case["depth"]
        or case["goal"] not in hit["output"]
        or not set(hit["commands"]).issubset(case["commands"])
    ):
        raise ValueError("inconsistent replay")
    return {"solved": 1, "length": length, "executed": arm["executed"]}


def export(directory, plan, policies, report):
    """Attach only the relevant native witnesses to each exact comparison."""
    measurements = {}
    pointers = {}
    for index, (case, row) in enumerate(
        zip(plan["cases"], report["cases"], strict=True)
    ):
        name = case["name"]
        if case != row["case"]:
            raise ValueError(f"case mismatch for {name}")
        arms = ("leader", "candidate")
        paired = [
            score(case, plan["stories"][name], policy, row[side])
            for side, policy in zip(arms, policies, strict=True)
        ]
        measurements[name] = {}
        for key, fields in (
            ("solved", ("stop", "results")),
            ("length", ("verified_length", "results")),
            ("executed", ("stop", "turns", "executed")),
        ):
            measurements[name][key] = [arm[key] for arm in paired]
            pointers[name, key] = [
                f"/native/cases/{index}/{side}/{field}"
                for side in arms
                for field in fields
            ]
    build = plan["protocol"]["evaluator"]
    exact_bundle(
        directory,
        plan,
        *(f"{build}/{policy}" for policy in policies),
        measurements,
        [{"key": "replay", "verdict": "pass"}],
        report,
        witnesses=pointers,
    )


def run(args):
    """Reserve one attempt per policy and return the ledger's paired decisions."""
    plan = freeze(args)
    out = args.output
    out.mkdir(parents=True)
    (out / "plan.json").write_bytes(encode(plan))
    suite = out / "suite.json"
    suite.write_bytes(encode(plan["cases"]))
    baseline, *candidates = args.policies
    build = plan["protocol"]["evaluator"]
    ledger = Ledger(out / "study.sqlite")
    with closing(ledger.db):
        study = ledger.register(out / "plan.json", f"{build}/{baseline}")
        for candidate in tqdm(candidates, unit="policy"):
            policies = (baseline, candidate)
            proposal = {"arm": f"{build}/{candidate}", "source": "explore"}
            lease = ledger.ask(study, [proposal])
            try:
                report = decode(
                    subprocess.check_output([args.solver, "--study", suite, *policies])
                )
                if digest(args.solver.read_bytes()) != build:
                    raise ValueError("solver executable changed during study")
                export(out / candidate, plan, policies, report)
            except (
                OSError,
                subprocess.CalledProcessError,
                ValueError,
                KeyError,
                TypeError,
            ) as error:
                bundle(
                    out / candidate,
                    plan,
                    lease["baseline"],
                    proposal["arm"],
                    [],
                    [],
                    {"error": str(error)},
                    status="invalid",
                )
                ledger.ingest(out / candidate, lease["token"])
                raise
            ledger.ingest(out / candidate, lease["token"])
        return ledger.show(study)


def main(argv=None):
    """Print a reusable scorecard on stdout."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("suite", type=Path)
    parser.add_argument("policies", nargs="+", choices=("edges", "globals", "all"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--protect-work", action="store_true")
    args = parser.parse_args(argv)
    if len(args.policies) < 2:
        parser.error("supply a baseline and at least one candidate")
    print(json.dumps(run(args), sort_keys=True))


if __name__ == "__main__":
    main()

"""Run paired V3 searches under a frozen Stoneburner plan."""

import argparse
import json
import subprocess
from contextlib import closing
from functools import partial
from importlib.metadata import version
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
    build = digest(args.solver.read_bytes())
    reference = (
        digest(args.baseline_solver.read_bytes()) if args.baseline_solver else build
    )
    candidates = args.policies[1:]
    if len(set(candidates)) != len(candidates) or (
        build == reference and args.policies[0] in candidates
    ):
        raise ValueError("expected distinct build and policy pairs")
    roles = {
        "solved": "required",
        "length": "required",
        "executed": "required" if args.protect_work else "diagnostic",
    }
    return {
        "project": "invisisolver",
        "scope": "confirmation" if args.confirm_from else "development",
        "budget": len(args.policies) - 1,
        "protocol": {
            "evaluator": build,
            "baseline": reference,
            "adapter": "single-policy/v3",
            "pystoneburner": version("pystoneburner"),
            "stoneburner_censored_v1": True,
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
        return {"solved": 0, "length": None, "executed": arm["executed"]}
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


def identities(plan, policies):
    """Bind both strategies to the binaries that executed them."""
    baseline, candidate = policies
    protocol = plan["protocol"]
    return f"{protocol['baseline']}/{baseline}", f"{protocol['evaluator']}/{candidate}"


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
    exact_bundle(
        directory,
        plan,
        *identities(plan, policies),
        measurements,
        [{"key": "replay", "verdict": "pass"}],
        report,
        witnesses=pointers,
    )


def measure(binary, expected, suite, policy):
    """Collect one independently replayed policy without native scoring."""
    rows = decode(subprocess.check_output([binary, "--evaluate", suite, policy]))[
        "cases"
    ]
    if digest(binary.read_bytes()) != expected:
        raise ValueError("solver executable changed during study")
    return rows


def evaluate(args, plan, candidate, record):
    """Pair measurements by frozen case before handing them to Stoneburner."""
    policies = (plan["policies"][0], candidate)
    directory = args.output / candidate
    suite = args.output / "suite.json"
    protocol = plan["protocol"]
    try:
        leader = measure(
            args.baseline_solver or args.solver,
            protocol["baseline"],
            suite,
            policies[0],
        )
        trial = measure(args.solver, protocol["evaluator"], suite, candidate)
        report = {"cases": []}
        for left, right in zip(leader, trial, strict=True):
            if left["case"] != right["case"]:
                raise ValueError("mismatched policy cases")
            report["cases"].append(
                {
                    "case": left["case"],
                    "leader": left["result"],
                    "candidate": right["result"],
                }
            )
        export(directory, plan, policies, report)
    except (
        OSError,
        subprocess.CalledProcessError,
        ValueError,
        KeyError,
        TypeError,
    ) as error:
        bundle(
            directory,
            plan,
            *identities(plan, policies),
            [],
            [],
            {"error": str(error)},
            status="invalid",
        )
        record(directory)
        raise
    return record(directory)


def develop(args, plan, ledger, study):
    """Let the ledger choose among policies with no previous dispatch."""
    build = plan["protocol"]["evaluator"]
    attempted = {entry["proposal"]["arm"] for entry in ledger.history(study)}
    proposals = [
        {"arm": f"{build}/{policy}", "source": "explore", "policy": policy}
        for policy in plan["policies"][1:]
        if f"{build}/{policy}" not in attempted
    ]
    for _ in tqdm(
        range(min(args.limit or len(proposals), len(proposals))), unit="policy"
    ):
        lease = ledger.ask(study, proposals)
        if lease is None:
            break
        evaluate(
            args,
            plan,
            lease["proposal"]["policy"],
            partial(ledger.ingest, token=lease["token"]),
        )
    return ledger.show(study)


def run(args):
    """Freeze inputs before dispatch and keep confirmation evidence separate."""
    plan = freeze(args)
    out = args.output
    manifest = out / "plan.json"
    suite = out / "suite.json"
    root = args.confirm_from or out
    database = root / "study.sqlite"
    if (args.resume or args.confirm_from) and not database.is_file():
        raise ValueError("missing development ledger")
    if args.resume:
        if manifest.read_bytes() != encode(plan) or suite.read_bytes() != encode(
            plan["cases"]
        ):
            raise ValueError("changed frozen study")
    else:
        out.mkdir(mode=0o700, parents=True)
        manifest.write_bytes(encode(plan))
        suite.write_bytes(encode(plan["cases"]))
    ledger = Ledger(database)
    baseline, challenger = identities(plan, args.policies[:2])
    with closing(ledger.db):
        if args.resume or args.confirm_from:
            study = digest((root / "plan.json").read_bytes())
            ledger.plan(study)
            if ledger.current()[1] != baseline:
                raise ValueError("wrong ledger baseline")
        else:
            study = ledger.register(manifest, baseline)
        if args.confirm_from:
            candidate = args.policies[1]
            ledger.lock(study, challenger, args.primary, manifest)
            return evaluate(args, plan, candidate, ledger.confirm)
        return develop(args, plan, ledger, study)


def main(argv=None):
    """Print a reusable scorecard on stdout."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("suite", type=Path)
    parser.add_argument(
        "policies",
        nargs="+",
        choices=("exact", "world", "world-globals", "edges", "globals", "all"),
    )
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument(
        "--baseline-solver",
        type=Path,
        help="evaluate the first policy on this reference build",
    )
    parser.add_argument("--protect-work", action="store_true")
    parser.add_argument("--limit", type=int, help="maximum new development attempts")
    parser.add_argument(
        "--resume", action="store_true", help="continue an unchanged development plan"
    )
    parser.add_argument(
        "--confirm-from",
        type=Path,
        help="lock a nomination from this development directory",
    )
    parser.add_argument("--primary", choices=("solved", "length", "executed"))
    args = parser.parse_args(argv)
    if args.limit is not None and args.limit < 1:
        parser.error("expected a positive limit")
    if args.confirm_from:
        if args.resume or args.limit or not args.primary or len(args.policies) != 2:
            parser.error("confirmation needs one pair, --primary and a fresh run")
    elif args.primary:
        parser.error("--primary requires --confirm-from")
    if len(args.policies) < 2:
        parser.error("supply a baseline and at least one candidate")
    print(json.dumps(run(args), sort_keys=True))


if __name__ == "__main__":
    main()

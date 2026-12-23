"""Run paired V3 searches under a frozen Stoneburner plan."""

import argparse
import json
import os
import re
import subprocess
from contextlib import closing
from functools import partial
from importlib.metadata import version
from pathlib import Path

from stoneburner import Repairs, bundle, exact_bundle
from stoneburner.contract import decode, digest, encode
from stoneburner.ledger import Ledger
from tqdm import tqdm

TRIAGE = {
    "score_gap": "min",
    "deposited": "max",
    "rooms": "max",
    "since_gain": "min",
    "novelty_pruned": "min",
    "point_losses": "min",
    "terminal": "min",
    "retained": "min",
    "turns": "min",
}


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
    victory = args.policies[0].startswith("victory-")
    diagnostics = TRIAGE if victory else {}
    if victory:
        if args.confirm_from or any(case["seed"] != 1 for case in cases):
            raise ValueError("victory requires development mode and seed 1")
        roles.update(dict.fromkeys(diagnostics, "diagnostic"))
    return {
        "project": "invisisolver",
        "scope": "confirmation" if args.confirm_from else "development",
        "budget": len(args.policies) - 1,
        "protocol": {
            "evaluator": build,
            "baseline": reference,
            "adapter": "victory/v1" if victory else "single-policy/v3",
            **({"rayon_threads": 2} if victory else {}),
            "pystoneburner": version("pystoneburner"),
            "stoneburner_censored_v1": True,
            "stoneburner_exact_v1": {
                "solved": "max",
                "length": "min",
                "executed": "min",
                **diagnostics,
            },
            "stoneburner_paired_v1": {"length": "solved", "executed": "solved"},
        },
        "units": sorted(set(stories.values())),
        "stories": stories,
        "cases": cases,
        "policies": args.policies,
        "repairs": args.repair,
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


def victory_score(case, story, policy, arm):
    """Check the ordered search partition independently of speculative batch work."""
    search = arm["search"]
    stats = search["triage"]
    limit = int(policy.removeprefix("victory-"))
    if (
        search["story_sha256"],
        search["seed"],
        search["state_limit"],
        arm["ending"]["text"],
    ) != (story, case["seed"], limit, case["goal"]):
        raise ValueError("wrong victory inputs")
    stop = stats["stop"]
    won = search["won"]
    turns = stats["turns"]
    rejected = sum(stats[key] for key in ("novelty_pruned", "point_losses", "terminal"))
    if (
        stop not in {"goal", "budget", "frontier"}
        or won is not (stop == "goal")
        or not 1 <= stats["rooms"] <= stats["retained"] <= limit
        or (stop == "budget" and stats["retained"] != limit)
    ):
        raise ValueError("inconsistent victory stop")
    if (
        not 0 <= stats["last_gain"] <= turns <= stats["executed"]
        or turns != stats["retained"] - 1 + rejected + (stop != "frontier")
        or any(stats[k] < 0 for k in ("novelty_pruned", "point_losses", "terminal"))
    ):
        raise ValueError("inconsistent probe counts")
    if not 0 <= search["score"] <= arm["score"] == arm["sources"]["total"] or (
        won and not search["commands"]
    ):
        raise ValueError("inconsistent victory report")
    return {
        "solved": int(won),
        "length": len(search["commands"]) if won else None,
        "executed": stats["executed"],
        "score_gap": arm["score"] - search["score"],
        "deposited": len(search["deposited"]),
        "since_gain": turns - stats["last_gain"],
        **{key: stats[key] for key in TRIAGE if key in stats},
    }


def identities(plan, policies):
    """Bind both strategies to the binaries that executed them."""
    baseline, candidate = policies
    protocol = plan["protocol"]
    return f"{protocol['baseline']}/{baseline}", f"{protocol['evaluator']}/{candidate}"


LITERAL_FIELDS = {
    "solved": ("stop", "results"),
    "length": ("verified_length", "results"),
    "executed": ("stop", "turns", "executed"),
}


def export(directory, plan, policies, report):
    """Attach only the relevant native witnesses to each exact comparison."""
    victory = plan["protocol"]["adapter"] == "victory/v1"

    measurements = {}
    pointers = {}
    for index, (case, row) in enumerate(
        zip(plan["cases"], report["cases"], strict=True)
    ):
        name = case["name"]
        if case != row["case"]:
            raise ValueError(f"case mismatch for {name}")
        paired = [
            (victory_score if victory else score)(
                case, plan["stories"][name], policy, row[side]
            )
            for side, policy in zip(("leader", "candidate"), policies, strict=True)
        ]
        measurements[name] = {}
        for key in paired[0]:
            fields = ("search", "score") if victory else LITERAL_FIELDS[key]
            measurements[name][key] = [arm[key] for arm in paired]
            pointers[name, key] = [
                f"/native/cases/{index}/{side}/{field}"
                for side in ("leader", "candidate")
                for field in fields
            ]
    gate = {"key": "replay", "verdict": "pass"}
    if plan["repairs"]:
        gate["witnesses"] = ["/native/proposal", "/measurements"]
    exact_bundle(
        directory,
        plan,
        *identities(plan, policies),
        measurements,
        [gate],
        report,
        witnesses=pointers,
    )


def measure(binary, expected, suite, policy, plan):
    """Collect one independently replayed policy without native scoring."""
    if plan["protocol"]["adapter"] == "victory/v1":
        rows = []
        for case in plan["cases"]:
            command = [
                binary,
                case["story"],
                "--victory",
                case["goal"],
                policy.removeprefix("victory-"),
            ]
            env = dict(
                os.environ, RAYON_NUM_THREADS=str(plan["protocol"]["rayon_threads"])
            )
            report = decode(subprocess.check_output(command, env=env))
            rows.append({"case": case, "result": report})
    else:
        rows = decode(subprocess.check_output([binary, "--evaluate", suite, policy]))[
            "cases"
        ]
    if digest(binary.read_bytes()) != expected:
        raise ValueError("solver executable changed during study")
    return rows


def evaluate(args, plan, candidate, record, proposal=None):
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
            plan,
        )
        trial = measure(args.solver, protocol["evaluator"], suite, candidate, plan)
        report = {"cases": [], "proposal": proposal}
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


def observe(book, ledger, study, plan, proposal):
    """Reconstruct paired solve outcomes from digest-checked ledger evidence."""
    evidence = ledger.explain(study, proposal["arm"], gate="replay")["witnesses"]
    if evidence["/native/proposal"] != proposal:
        raise ValueError("repair proposal differs from its lease")
    pairs = evidence["/measurements"]

    def population(side):
        return [
            (name, story, bool(pairs[name]["solved"][side]))
            for name, story in plan["stories"].items()
        ]

    if book is None:
        book = Repairs(ledger.current()[1], population(0))
    book.observe(proposal, population(1))
    return book


def proposals(plan, attempted, book):
    """Offer a directed child only for observed losses of its declared parent."""
    build = plan["protocol"]["evaluator"]
    children = {child for _, child in plan["repairs"]}
    if book is not None:
        options = []
        for parent, child in plan["repairs"]:
            arm, base = f"{build}/{child}", f"{build}/{parent}"
            if arm not in attempted and base in book.history:
                lost = book.history[base]["baseline"]["lost"]
                if lost:
                    options.append((arm, base, child, lost))
        selection = book.plan(options, remaining=plan["budget"] - len(attempted))
        if "proposal" in selection:
            choice = selection["proposal"]
            return [{**choice, "policy": choice["intervention"]}]
    return [
        {"arm": f"{build}/{policy}", "source": "explore", "policy": policy}
        for policy in plan["policies"][1:]
        if f"{build}/{policy}" not in attempted and policy not in children
    ]


def develop(args, plan, ledger, study):
    """Resume reservations and directed repair history from the ledger."""
    attempted = set()
    book = None
    for entry in ledger.history(study):
        proposal = entry["proposal"]
        attempted.add(proposal["arm"])
        if plan["repairs"] and entry["state"] not in {"invalid", "expired", "active"}:
            book = observe(book, ledger, study, plan, proposal)
    remaining = plan["budget"] - len(attempted)
    for _ in tqdm(range(min(args.limit or remaining, remaining)), unit="policy"):
        lease = ledger.ask(study, proposals(plan, attempted, book))
        if lease is None:
            break
        proposal = lease["proposal"]
        evaluate(
            args,
            plan,
            proposal["policy"],
            partial(ledger.ingest, token=lease["token"]),
            proposal,
        )
        attempted.add(proposal["arm"])
        if plan["repairs"]:
            book = observe(book, ledger, study, plan, proposal)
    result = ledger.show(study)
    if book is not None:
        result["repairs"] = book.history
    return result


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
        help="literal policies or victory-N retained state budgets",
    )
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument(
        "--baseline-solver",
        type=Path,
        help="evaluate the first policy on this reference build",
    )
    parser.add_argument(
        "--repair",
        nargs=2,
        action="append",
        default=[],
        metavar=("PARENT", "CHILD"),
        help="reserve a later candidate to recover the parent's lost solves",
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
    literal = {"exact", "world", "world-globals", "edges", "globals", "all"}
    if not set(args.policies) <= literal and not all(
        re.fullmatch(r"victory-[1-9][0-9]*", p) for p in args.policies
    ):
        parser.error("use literal policies or victory-N throughout")
    children = set()
    for parent, child in args.repair:
        if (
            args.confirm_from
            or child in children
            or child not in args.policies[1:]
            or parent not in args.policies[1 : args.policies.index(child, 1)]
        ):
            parser.error(
                "each repair needs an earlier candidate parent and a unique child in development"
            )
        children.add(child)
    print(json.dumps(run(args), sort_keys=True))


if __name__ == "__main__":
    main()

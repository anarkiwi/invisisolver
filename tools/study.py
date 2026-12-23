"""Run paired V3 searches under a frozen Stoneburner plan."""

import argparse
import json
import os
import re
import subprocess
from collections import defaultdict
from functools import partial
from importlib.metadata import version
from pathlib import Path
from statistics import fmean
from tempfile import NamedTemporaryFile, mkdtemp

from stoneburner import (
    Ledger,
    bundle,
    decode,
    digest,
    encode,
    exact_bundle,
    exact_plan,
    pair_rows,
)
from tqdm import tqdm

PLANNERS = {"symbolic", "causal", "subgoals", "semantic", "temporal"}
EXPERIMENT = {"autonomous", "milestones", "dependencies"}
PLANNING_POLICIES = PLANNERS | EXPERIMENT
KINDS = {"local", "milestone", "joint", "terminal"}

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


def planner_inputs(cases):
    """Freeze fixture bytes and the prerequisite graph used for diagnostics."""
    fixtures = {}
    targets = {}
    for case in cases:
        path = case["fixture"]
        if path not in fixtures:
            data = Path(path).read_bytes()
            fixtures[path] = digest(data)
            targets[path] = {
                goal["id"]: goal.get("requires", {})
                for goal in decode(data)["goals"]
                if "id" in goal
            }
    return {
        "fixtures": fixtures,
        "requires": {c["name"]: targets[c["fixture"]][c["target"]] for c in cases},
    }


def study_protocol(args, cases, build, reference):
    """Protect paired outcomes and separate assisted development from qualification."""
    victory = args.policies[0].startswith("victory-")
    planner = args.policies[0] in PLANNING_POLICIES
    if any(("kind" in case) != planner for case in cases):
        raise ValueError("planner policies require a planner suite and vice versa")
    roles = {
        "solved": "required",
        "length": "required",
        "executed": "required" if args.protect_work else "diagnostic",
    }
    adapter, diagnostics = "single-policy/v3", {}
    if victory:
        if args.confirm_from or any(case["seed"] != 1 for case in cases):
            raise ValueError("victory requires development mode and seed 1")
        adapter, diagnostics = "victory/v1", TRIAGE
    if planner:
        if any(c["kind"] not in KINDS for c in cases):
            raise ValueError("unknown planner goal kind")
        adapter, diagnostics = "planner/v1", {"states": "min"}
        if args.policies[0] in EXPERIMENT:
            if args.confirm_from or any(
                c["kind"] == "local" or c.get("setup") for c in cases
            ):
                raise ValueError(
                    "assistance experiments require fresh development cases"
                )
            adapter = "assistance/v1"
            diagnostics["achieved"] = "max"
    roles.update(dict.fromkeys(diagnostics, "diagnostic"))
    local = {c["name"] for c in cases if c.get("kind") == "local"}
    metrics = {"solved": "max", **diagnostics}
    paired = None
    if len(local) < len(cases):
        metrics.update(length="min", executed="min")
        paired = {"length": "solved", "executed": "solved"}
    spec = exact_plan(
        [c["name"] for c in cases],
        metrics,
        roles={k: roles[k] for k in metrics},
        paired=paired,
        censored=bool(paired),
    )
    coordinates = [
        dict(row, role="diagnostic") if row["group"] in local else row
        for row in spec["coordinates"]
        if row["group"] not in local or row["key"] in ("solved", "states")
    ]
    rules = {
        "evaluator": build,
        "baseline": reference,
        "adapter": adapter,
        "pystoneburner": version("pystoneburner"),
        **spec["protocol"],
    }
    if getattr(args, "ir_coverage", False):
        if adapter != "planner/v1":
            raise ValueError("IR coverage requires a planner comparison")
        rules["ir_coverage"] = "setup-and-solution/v1"
    if victory or planner:
        rules["rayon_threads"] = 2
    spec["gates"] = ["replay"]
    if adapter == "assistance/v1":
        spec["gates"].append("unassisted")
    return {"protocol": rules, "coordinates": coordinates, "gates": spec["gates"]}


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
    return {
        "project": "invisisolver",
        "scope": "confirmation" if args.confirm_from else "development",
        "budget": len(args.policies) - 1,
        **study_protocol(args, cases, build, reference),
        **(planner_inputs(cases) if args.policies[0] in PLANNING_POLICIES else {}),
        "units": sorted(set(stories.values())),
        "stories": stories,
        "cases": cases,
        "policies": args.policies,
        "repairs": args.repair,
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


def planner_score(case, story, policy, arm):
    """Validate the replay against a state limit independent of VM executions."""
    if (arm["story_sha256"], arm["seed"], arm["policy"]) != (
        story,
        case["seed"],
        policy,
    ):
        raise ValueError("wrong planner inputs")
    states, executed = arm["states"], arm["executed"]
    if not all(
        isinstance(n, int) and not isinstance(n, bool) for n in (states, executed)
    ):
        raise ValueError("invalid planner counters")
    if not 1 <= states <= case["budget"] or executed < 0:
        raise ValueError("invalid planner work")
    commands, length = arm["commands"], arm["verified_length"]
    if length is None:
        if arm["stop"] not in {"depth", "budget"} or commands != []:
            raise ValueError("inconsistent planner miss")
    elif not isinstance(length, int) or isinstance(length, bool):
        raise ValueError("invalid planner length")
    elif (
        arm["stop"] != "goal"
        or not isinstance(commands, list)
        or not all(isinstance(cmd, str) and cmd.strip() for cmd in commands)
        or not 1 <= length == len(commands) <= case["depth"]
    ):
        raise ValueError("inconsistent planner replay")
    metrics = {"solved": int(length is not None), "states": states}
    if case["kind"] != "local":
        metrics.update(length=length, executed=executed)
    return metrics


def assistance_score(case, story, policy, arm):
    """Keep reached predicates diagnostic even on a replayed win."""
    metrics = planner_score(case, story, policy, arm)
    progress, prefix = arm["progress"], arm["prefix"]
    if (
        not all(isinstance(items, list) for items in (progress, prefix))
        or not all(isinstance(item, str) and item.strip() for item in progress + prefix)
        or len(set(progress)) != len(progress)
        or case["goal"] in progress
        or len(prefix) > (0 if metrics["solved"] else case["depth"])
    ):
        raise ValueError("invalid assistance trace")
    if metrics["executed"] > 1_000_000:
        raise ValueError("assistance execution budget exceeded")
    attempts = arm["attempts"]
    if not isinstance(attempts, list) or not all(
        isinstance(item, dict)
        and isinstance(item["goal"], str)
        and item["goal"].strip()
        and item["stop"] in ("goal", "depth", "budget")
        for item in attempts
    ):
        raise ValueError("invalid attempts")
    for key in ("executed", "states"):
        counts = [item[key] for item in attempts]
        if (
            not all(
                isinstance(n, int) and not isinstance(n, bool) and n >= 0
                for n in counts
            )
            or sum(counts) != metrics[key]
        ):
            raise ValueError(f"inconsistent total {key}")
    metrics["achieved"] = len(progress)
    return metrics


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
PLANNER_FIELDS = {
    "solved": ("stop", "commands"),
    "length": ("verified_length", "commands"),
    "executed": ("stop", "executed"),
    "states": ("stop", "states"),
}
ADAPTERS = {
    "single-policy/v3": (score, LITERAL_FIELDS),
    "planner/v1": (planner_score, PLANNER_FIELDS),
    "assistance/v1": (
        assistance_score,
        {**PLANNER_FIELDS, "achieved": ("progress", "attempts", "prefix")},
    ),
    "victory/v1": (victory_score, {}),
}


def export(directory, plan, policies, report):
    """Attach only the relevant native witnesses to each exact comparison."""
    adapter = ADAPTERS[plan["protocol"]["adapter"]]

    measurements = {}
    pointers = {}
    for index, (case, row) in enumerate(
        zip(plan["cases"], report["cases"], strict=True)
    ):
        name = case["name"]
        if case != row["case"]:
            raise ValueError(f"case mismatch for {name}")
        before, after = (
            adapter[0](case, plan["stories"][name], policy, row[side])
            for side, policy in zip(("leader", "candidate"), policies, strict=True)
        )
        measurements.update(pair_rows({name: before}, {name: after}, before))
        for key in before:
            pointers[name, key] = [
                f"/native/cases/{index}/{side}/{field}"
                for side in ("leader", "candidate")
                for field in adapter[1].get(key, ("search", "score"))
            ]
    gates = [{"key": "replay", "verdict": "pass"}]
    if plan["repairs"] or "fixtures" in plan:
        gates[0]["witnesses"] = ["/native/proposal", "/measurements"]
    if "unassisted" in plan["gates"]:
        gates.append({"key": "unassisted", "verdict": "untested"})
    exact_bundle(
        directory,
        plan,
        *identities(plan, policies),
        measurements,
        gates,
        report,
        witnesses=pointers,
    )


def measure(binary, expected, suite, policy, plan):
    """Collect one independently replayed policy without native scoring."""
    protocol = plan["protocol"]
    env = None
    if "rayon_threads" in protocol:
        env = dict(os.environ, RAYON_NUM_THREADS=str(protocol["rayon_threads"]))
    if protocol["adapter"] == "victory/v1":
        rows = []
        for case in plan["cases"]:
            command = [
                binary,
                case["story"],
                "--victory",
                case["goal"],
                policy.removeprefix("victory-"),
            ]
            report = decode(subprocess.check_output(command, env=env))
            rows.append({"case": case, "result": report})
    else:
        mode = "--evaluate-planner" if "fixtures" in plan else "--evaluate"
        rows = decode(subprocess.check_output([binary, mode, suite, policy], env=env))[
            "cases"
        ]
        for path, sha in plan.get("fixtures", {}).items():
            if digest(Path(path).read_bytes()) != sha:
                raise ValueError(f"fixture changed during study: {path}")
    if digest(binary.read_bytes()) != expected:
        raise ValueError("solver executable changed during study")
    return rows


def ir_coverage(binary, plan, rows, directory):
    """Replay candidate routes independently of ranking and bind stats to cases."""
    coverage = {}
    for row in tqdm(rows, desc="IR coverage", unit="case"):
        case = row["case"]
        commands = [*case.get("setup", []), *row["result"]["commands"]]
        with NamedTemporaryFile(dir=directory) as script:
            script.write("\n".join(commands).encode())
            script.flush()
            command = [
                binary,
                case["story"],
                "--ir",
                "--handlers",
                "--stats",
                f"--seed={case['seed']}",
                f"--trace={script.name}",
            ]
            report = decode(subprocess.check_output(command))
        stats = report["stats"]
        replay = stats["replay"]
        if (
            report["story_sha256"] != plan["stories"][case["name"]]
            or replay["turns"] != len(commands)
            or replay["mismatches"]
        ):
            raise ValueError(f"IR replay failed for {case['name']}")
        coverage[case["name"]] = stats
    if digest(binary.read_bytes()) != plan["protocol"]["evaluator"]:
        raise ValueError("solver changed during IR coverage")
    return coverage


def evaluate(args, plan, candidate, record, proposal=None):
    """Pair measurements by frozen case before handing them to Stoneburner."""
    policies = (plan["policies"][0], candidate)
    directory = args.output / candidate
    if directory.exists():
        directory = Path(mkdtemp(prefix=f"{candidate}-", dir=args.output))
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
        if protocol.get("ir_coverage"):
            report["ir_coverage"] = ir_coverage(args.solver, plan, trial, args.output)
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


def replay_population(stories, proposal, evidence):
    """Project verified comparisons onto paired story-clustered solves."""
    if evidence["/native/proposal"] != proposal:
        raise ValueError("repair proposal differs from its lease")
    pairs = evidence["/measurements"]

    def population(side):
        return [
            (name, story, bool(pairs[name]["solved"][side]))
            for name, story in stories.items()
        ]

    return population(0), population(1)


def proposals(plan, state):
    """Offer a directed child only for observed losses of its declared parent."""
    book = state.book
    build = plan["protocol"]["evaluator"]
    children = {child for _, child in plan["repairs"]}
    if book is not None:
        options = []
        for parent, child in plan["repairs"]:
            arm, base = f"{build}/{child}", f"{build}/{parent}"
            if arm not in state.used and base in book.history:
                lost = book.history[base]["baseline"]["lost"]
                if lost:
                    options.append((arm, base, child, lost))
        selection = book.plan(options, remaining=state.remaining)
        if "proposal" in selection:
            choice = selection["proposal"]
            return [{**choice, "policy": choice["intervention"]}]
    return [
        {"arm": f"{build}/{policy}", "source": "explore", "policy": policy}
        for policy in plan["policies"][1:]
        if f"{build}/{policy}" not in state.used and policy not in children
    ]


def planner_summary(plan, measurements, side):
    """Weight each story equally and flag failed compositions of solved goals."""
    by_kind = {}
    reached = defaultdict(set)
    missed = []
    for case in plan["cases"]:
        name = case["name"]
        counts = by_kind.setdefault(case["kind"], {}).setdefault(
            plan["stories"][name], {"solved": 0, "total": 0}
        )
        counts["total"] += 1
        key = (case["fixture"], tuple(case.get("setup", ())))
        if measurements[name]["solved"][side]:
            counts["solved"] += 1
            reached[key].add(case["target"])
        elif plan["requires"][name]:
            missed.append((name, key))
    gaps = []
    for name, key in missed:
        requirements = plan["requires"][name]
        every = set(requirements.get("all", []))
        some = set(requirements.get("any", []))
        if (
            (every or some)
            and every <= reached[key]
            and (not some or some & reached[key])
        ):
            gaps.append(name)
    summary = {
        "by_kind": by_kind,
        "macro": {
            kind: fmean(c["solved"] / c["total"] for c in stories.values())
            for kind, stories in by_kind.items()
        },
        "dependency_gaps": gaps,
    }
    if "unassisted" in plan.get("gates", []):
        summary["achieved"] = {
            name: metrics["achieved"][side] for name, metrics in measurements.items()
        }
    return summary


def develop(args, plan, ledger, study):
    """Resume reservations and directed repair history from the ledger."""
    state = (
        ledger.resume(
            study, gate="replay", population=partial(replay_population, plan["stories"])
        )
        if plan["repairs"]
        else ledger.resume(study)
    )
    limit = min(args.limit or state.remaining, state.remaining)
    for _ in tqdm(range(limit), unit="policy"):
        lease = ledger.ask(study, proposals(plan, state), revision=state.revision)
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
        state.used.add(proposal["arm"])
        state.remaining -= 1
        if plan["repairs"]:
            row = ledger.explain(
                study, proposal["arm"], gate="replay", revision=state.revision
            )
            state.observe(proposal, row["witnesses"])
    result = ledger.show(study)
    if state.book is not None:
        result["repairs"] = state.book.history
    if "fixtures" in plan:
        summaries = result["planner"] = {}
        for arm, decision in result["arms"].items():
            if decision["decision"] == "invalid":
                continue
            witnesses = ledger.explain(study, arm, gate="replay")["witnesses"]
            if not summaries:
                summaries[result["baseline"]] = planner_summary(
                    plan, witnesses["/measurements"], 0
                )
            summaries[arm] = planner_summary(plan, witnesses["/measurements"], 1)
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
    baseline, challenger = identities(plan, args.policies[:2])
    with Ledger(database) as ledger:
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
        help="literal policies, planner policies, assistance experiments or victory-N budgets",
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
    parser.add_argument(
        "--ir-coverage",
        action="store_true",
        help="attach lifted handler and replay coverage to planner evidence",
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
    if not any(
        set(args.policies) <= group for group in (literal, PLANNERS, EXPERIMENT)
    ) and not all(re.fullmatch(r"victory-[1-9][0-9]*", p) for p in args.policies):
        parser.error(
            "use one group throughout: literal, causal/subgoals/semantic/temporal/symbolic, "
            "autonomous/milestones/dependencies or victory-N"
        )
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

"""Measure retained milestones on fresh replays at fixed search budgets."""

import argparse
import csv
import hashlib
import json
import subprocess
import sys
from pathlib import Path
from statistics import mean

from tqdm import tqdm


def ratio(value, total):
    """Leave undefined rates absent from numerical comparisons."""
    return value / total if total else None


def efficiency(row):
    """Measure observed work and distinct prerequisites across search branches."""
    search = row["search"] or {}
    parser = search.get("parser") or {}
    fresh = search.get("expanded", search.get("fresh"))
    duplicates = search.get("duplicates")
    gates, missing = set(), set()
    for issue in parser.get("unresolved", {}).values():
        for gate, facts in issue.get("prerequisites", {}).items():
            gates.add(gate)
            missing.update(facts)
    return {
        "probes_per_retained": ratio(
            row["probes"], (row["replay"] or {}).get("retained")
        ),
        "duplicate_fraction": (
            ratio(duplicates, duplicates + fresh)
            if duplicates is not None and fresh is not None
            else None
        ),
        "parser_match_fraction": ratio(parser.get("matched"), parser.get("modeled")),
        "candidate_gates": len(gates) if "recovery" in search else None,
        "missing_facts": len(missing) if "recovery" in search else None,
    }


def table(paths):
    """Compare saved runs without reloading the story or executing a solver."""

    def fields(source, *keys):
        return {key: (source or {}).get(key) for key in keys}

    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    header = True
    for path in paths:
        report = json.loads(path.read_bytes())
        for row in (r for series in report["series"] for r in series["runs"]):
            search = row["search"] or {}
            cells = {
                "report": path,
                "story": report["story_sha256"][:12],
                **fields(report, "mode", "depth"),
                **fields(row, "seed", "budget", "probes", "stop"),
                **fields(row["replay"], "passed", "retained", "score"),
                **fields(
                    search,
                    "pending",
                    "actions_per_expansion",
                    "probes_since_progress",
                    "death_prunes",
                    "ordering_repairs",
                ),
                **fields(search.get("parser"), "bindings"),
                **efficiency(row),
                **fields(
                    search.get("recovery"),
                    "suppressed",
                    "opened",
                    "assisted",
                    "delivered",
                ),
            }
            if header:
                writer.writerow(cells)
                header = False
            writer.writerow(cells.values())


def invoke(command, payload=None):
    """Accept partial results only when the solver emitted a matching verdict."""
    result = subprocess.run(
        command,
        input=json.dumps(payload) if payload is not None else None,
        text=True,
        capture_output=True,
        check=False,
    )
    if not result.stdout or result.returncode not in (0, 1):
        raise RuntimeError(result.stderr)
    row = json.loads(result.stdout)
    if result.returncode != int(not row.get("passed", True)):
        raise RuntimeError(f"Inconsistent solver exit status: {result.stderr}")
    return row


def guided(args, case, seed, budget):
    """Run the literal evaluator with the oracle withheld until replay."""
    literal = dict(case, story=str(args.story), seed=seed, budget=budget)
    suite = invoke([args.solver, "--evaluate", "/dev/stdin", "guided"], [literal])
    result = suite["cases"][0]["result"]
    levels = result["levels"]
    search = {
        key: sum(level[key] for level in levels)
        for key in (
            "candidate_links",
            "deaths",
            "skipped_deaths",
            "hazards",
            "survived",
            "duplicates",
            "fresh",
            "grouped",
            "postponed",
            "reused",
        )
    }
    parents = children = 0
    for level, following in zip(levels, levels[1:]):
        if following["fallback"] == level["fallback"]:
            parents += level["frontier"]
            children += following["frontier"]
    search["children_per_parent"] = ratio(children, parents)
    links = result["resolutions"]
    search["resolved_links"] = len(links)
    search["resolved_death_links"] = sum(link["blocked"] == "death" for link in links)
    search["protection_candidates"] = sum(len(level["protections"]) for level in levels)
    search["fallback"] = any(level["fallback"] for level in levels)
    hit = result["results"]
    return {
        "inputs": hit[0]["commands"] if hit else None,
        "executed": result["executed"],
        "stop": result["stop"],
        "search": search,
    }


def plan(args, seed, budget):
    """Search from boot with the supplied oracle and optional domain methods."""
    extra = [args.domain] if args.domain else []
    row = invoke(
        [
            args.solver,
            args.story,
            f"--{args.planner}",
            args.model,
            args.oracle,
            *extra,
            str(args.depth),
            str(seed),
            str(budget),
        ]
    )
    if "search" in row:
        search = row["search"]
        search["probes_since_progress"] = (
            row["executed"] - search["last_progress_probe"]
        )
        search["actions_per_expansion"] = ratio(search["generated"], search["expanded"])
    row["stop"] = (
        "win" if row["passed"] else ("blocked" if extra else row["blocked"]["reason"])
    )
    return row


def unmet(gate, times):
    """Simplify ordering gates at the next prompt using eligible history."""
    if isinstance(gate, list):
        return [pending for part in gate if (pending := unmet(part, times))]
    if isinstance(gate, dict) and "any" in gate:
        options = [unmet(part, times) for part in gate["any"]]
        return {"any": options} if all(options) else None
    name = gate if isinstance(gate, str) else gate["earlier"]
    return None if name in times else gate


def coverage(milestones, verdict, probes):
    """Use eligible observations and subtract live facts that were lost."""
    live = {item["id"] for item in milestones if item.get("live")}
    retained = set(verdict["met_at"]).difference(verdict["live_missing"])
    gained = sum(verdict["met_at"][name] > 0 for name in retained)
    return {
        "retained": len(retained),
        "coverage": ratio(len(retained), len(milestones)),
        "new": gained,
        "probes_per_new": ratio(probes, gained),
        "live_retained": len(retained & live),
        "live_total": len(live),
        "dependencies": {
            item["id"]: unmet(item["after"], verdict["met_at"])
            for item in milestones
            if item["id"] in verdict["blocked"]
        },
        **{
            key: verdict[key]
            for key in (
                "passed",
                "win",
                "required",
                "score",
                "death_banners",
                "violation",
                "met_at",
                "live_missing",
                "missed",
                "ready",
                "blocked",
                "needs_preparation",
                "pending",
            )
        },
    }


def trial(args, oracle, case, seed, budget):
    """Send only the seed and inputs to a separate oracle process."""
    result = guided(args, case, seed, budget) if case else plan(args, seed, budget)
    inputs = result["inputs"]
    probes = result["executed"]
    row = {
        "seed": seed,
        "budget": budget,
        "probes": probes,
        "stop": result["stop"],
        "search": result.get("search"),
        "replay": None,
    }
    if inputs is None:
        return row
    verdict = invoke(
        [args.solver, args.story, "--oracle", args.oracle, "-"],
        {"seed": seed, "inputs": inputs},
    )
    if (verdict["seed"], verdict["inputs"]) != (seed, len(inputs)) or (
        not case and verdict != result["verdict"]
    ):
        raise ValueError("Independent replay disagrees with planner")
    row["inputs"] = len(inputs)
    row["replay"] = coverage(oracle["milestones"], verdict, probes)
    return row


def summarize(rows):
    """Report the win rate over every seed, including searches with no route."""
    replays = [row["replay"] for row in rows if row["replay"] is not None]
    wins = sum(replay["passed"] for replay in replays)
    return {
        "budget": rows[0]["budget"],
        "trials": len(rows),
        "replayed": len(replays),
        "wins": wins,
        "win_rate": wins / len(rows),
        "mean_retained_on_replay": (
            mean(r["retained"] for r in replays) if replays else None
        ),
        "runs": rows,
    }


def digest(path):
    """Identify the exact inputs without publishing story data."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def benchmark(args):
    """Keep story, search inputs and depth fixed across the budget series."""
    oracle = json.loads(args.oracle.read_bytes())
    if digest(args.story) != oracle["story_sha256"]:
        raise ValueError("Story does not match oracle release")
    case = None
    if args.case is not None:
        cases = json.loads(args.suite.read_bytes())
        selected = [item for item in cases if item["name"] == args.case]
        if len(selected) != 1:
            raise ValueError(f"Expected one case named {args.case!r}")
        case = selected[0]
    sources = [args.solver, args.oracle, args.story, args.suite if case else args.model]
    rules = None
    if not case:
        model = json.loads(args.model.read_bytes())
        if "schema" not in model:
            rules = len(model["rules"])
    methods = 0
    if args.domain:
        sources.append(args.domain)
        methods = len(json.loads(args.domain.read_bytes())["methods"])
    report = {
        "mode": "guided" if case else args.planner,
        "story_sha256": oracle["story_sha256"],
        "sha256": {str(path): digest(path) for path in sources},
        "milestones": len(oracle["milestones"]),
        "depth": case["depth"] if case else args.depth,
        "supplied": {
            "milestone_graph": not case,
            "domain_methods": methods,
            "handwritten_rules": rules,
            "literal_case": args.case,
            "commands": len(case["commands"]) if case else None,
        },
        "series": [],
    }
    with tqdm(total=len(args.seeds) * len(args.budgets), unit="run") as progress:
        for budget in args.budgets:
            rows = []
            for seed in args.seeds:
                progress.set_description(
                    f"{report['mode']} seed {seed} budget {budget}"
                )
                row = trial(args, oracle, case, seed, budget)
                row["efficiency"] = efficiency(row)
                rows.append(row)
                progress.update()
            report["series"].append(summarize(rows))
    if any(
        digest(Path(path)) != expected for path, expected in report["sha256"].items()
    ):
        raise ValueError("Benchmark inputs changed during search")
    return report


def main(argv=None):
    """Run a series of cold searches for one release and level of assistance."""
    argv = sys.argv[1:] if argv is None else argv
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Use --table REPORT [REPORT ...] to compare saved reports as TSV.",
    )
    if argv[:1] == ["--table"]:
        parser.add_argument("--table", type=Path, nargs="+")
        table(parser.parse_args(argv).table)
        return
    parser.add_argument("story", type=Path)
    parser.add_argument("oracle", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--model", type=Path, help="Recovered IR or causal rules")
    mode.add_argument("--case", help="Guided literal case from --suite")
    parser.add_argument("--suite", type=Path, default=Path("tests/study-stories.json"))
    planner = parser.add_mutually_exclusive_group()
    planner.add_argument(
        "--destination",
        action="store_true",
        help="Use experimental destination routing with --model",
    )
    planner.add_argument(
        "--domain", type=Path, help="Run the full planner with this domain"
    )
    parser.add_argument("--depth", type=int)
    parser.add_argument("--budgets", nargs="+", type=int, default=[100, 1000, 10000])
    parser.add_argument("--seeds", nargs="+", type=int, default=[1])
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    if args.case is not None and (
        args.domain or args.destination or args.depth is not None
    ):
        parser.error("--domain, --destination and --depth require --model")
    args.planner = (
        "solve" if args.domain else "destination" if args.destination else "causal"
    )
    if args.depth is None:
        args.depth = 600
    if args.depth < 1 or any(
        min(seq) < 1 or len(seq) != len(set(seq)) for seq in (args.budgets, args.seeds)
    ):
        parser.error("Use positive bounds and distinct seeds and budgets")
    print(json.dumps(benchmark(args), indent=2))


if __name__ == "__main__":
    main()

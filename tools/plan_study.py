"""Compare frozen guided solvers and replay every seed independently in dfrotz."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from importlib.metadata import version
import json
from pathlib import Path
import subprocess

from stoneburner import (
    Ledger,
    encode,
    exact_bundle,
    exact_plan,
    native_witnesses,
    pair_rows,
)
from tqdm import tqdm

from tools import panel, repair_study
from tools.endings import PANEL, PLANET, ZORK
from tools.suspended import DIGEST

ENDINGS = {
    "planetfall": PANEL[PLANET][1:],
    "suspended": repair_study.markers(DIGEST),
    "zork1": PANEL[ZORK][1:],
    "zork2": (
        "conquered the Wizard of Frobozz",
        "Your score would be 400 (total of 400 points)",
    ),
    "zork3": ("completed your quest in ZORK.", "Your potential is 7 of a possible 7"),
}
METRICS = {"solved": "max", "length": "min", "probes": "min", "identical": "max"}


def metrics(args):
    """Keep lexical identity as a diagnostic for object-equivalent plans."""
    if getattr(args, "outcomes", False):
        return {k: v for k, v in METRICS.items() if k != "identical"}
    if args.objects:
        return {
            "solved": "max",
            "length": "min",
            "probes": "min",
            "same_objects": "max",
        }
    return METRICS


def inputs(root, game):
    """Map the release to its pinned human guide."""
    guide = {
        "planetfall": "oracle/planetfall.step1",
        "suspended": "oracle/suspended.txt",
    }
    return root / f"{game}.z3", root / guide.get(game, "ablation/zork1.jericho")


def freeze(args, cases):
    """Cluster all seeds of a story and bind both executable roles by digest."""
    fixtures = {game: inputs(args.target, game) for game in ENDINGS}
    files = {
        Path(__file__),
        Path(repair_study.__file__),
        *(p for pair in fixtures.values() for p in pair),
    }
    if args.objects:
        files.add(Path(panel.__file__))
    arm = "routes"
    if args.plans:
        audit = json.loads((args.plans / "audit.json").read_bytes())
        if audit.get("experiment") in ("order", "relaxed"):
            arm = audit["experiment"]
        files.update(args.plans / f"{game}.json" for game in ENDINGS)
        files.add(args.plans / "audit.json")
    hashes = {str(p): repair_study.digest(p) for p in files}
    stories = {
        name: hashes[str(fixtures[game][0])] for name, (game, _) in cases.items()
    }
    paired = dict.fromkeys(metrics(args).keys() - {"solved"}, "solved")
    plan = exact_plan(cases, metrics(args), paired=paired, censored=True)
    plan.update(
        project="invisisolver",
        scope="development",
        budget=1,
        policies=["guided", arm] if args.plans else ["rust", "ir"],
        units=sorted(set(stories.values())),
        stories=stories,
        gates=["replay"],
    )
    plan["protocol"].update(
        pystoneburner=version("pystoneburner"),
        inputs=hashes,
        endings=ENDINGS,
        seeds=args.seeds,
        vm=repair_study.digest(args.vm),
        baseline=repair_study.digest(args.baseline_solver),
        candidate=repair_study.digest(args.solver),
    )
    return plan


def invoke(command, stdin=None):
    """Bound both command generation and independent replay."""
    return subprocess.run(
        command, input=stdin, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def run_plan(solver, fixtures, case, plans, hashes):
    """Verify the requested external plan was actually executed."""
    game, seed = case
    cmd = [solver, fixtures[0], f"--{game}", fixtures[1], str(seed)]
    if plans:
        path = plans / f"{game}.json"
        cmd.append(f"--plan={path}")
    row = json.loads(invoke(cmd))
    if plans and row["plan_sha256"] != hashes[str(path)]:
        raise ValueError("wrong replacement plan")
    return row


def object_digest(solver, story, seed, commands):
    """Hash ordered prompt object deltas including boot from the pinned story."""
    turns = panel.replay_trace(solver, story, seed, commands)
    return sha256(encode([turn["objects"] for turn in turns])).hexdigest()


def measure(args, plan, solver, case, candidate=False):
    """Treat rejected reports and failed replays as unsolved with a diagnostic."""
    game, seed = case
    story, guide = inputs(args.target, game)
    hashes = plan["protocol"]["inputs"]
    try:
        row = run_plan(
            solver, (story, guide), case, args.plans if candidate else None, hashes
        )
        commands = row["commands"]
        probes = (
            row["probes"] if game != "planetfall" else row.get("probes", len(commands))
        )
        if (
            row["seed"] != seed
            or row["story_sha256"] != hashes[str(story)]
            or row["guide_sha256"] != hashes[str(guide)]
            or row["solved"] is not True
        ):
            raise ValueError("mismatched or unsolved report")
        if (
            not isinstance(commands, list)
            or not commands
            or not isinstance(probes, int)
            or probes < len(commands)
            or any(not isinstance(c, str) or c.splitlines() != [c] for c in commands)
        ):
            raise ValueError("invalid guided result")
        transcript = invoke(
            [args.vm, "-m", "-p", "-w", "240", "-s", str(seed), story],
            "\n".join(commands) + "\n",
        )
        if not all(marker in transcript for marker in ENDINGS[game]):
            raise ValueError("missing ending or score in dfrotz")
        return {
            "solved": 1,
            "length": len(commands),
            "probes": probes,
            "commands_sha256": sha256(encode(commands)).hexdigest(),
            "objects_sha256": (
                object_digest(solver, story, seed, commands) if args.objects else None
            ),
            "plan_stats": row.get("plan_stats"),
        }
    except (subprocess.SubprocessError, ValueError, KeyError, TypeError) as exc:
        return {
            "solved": 0,
            "length": None,
            "probes": None,
            "error": str(getattr(exc, "stderr", None) or exc).strip(),
        }


def compare(args, plan, cases):
    """Keep exact command digests in each paired witness."""

    def pair(case):
        before, after = (
            measure(args, plan, solver, case, candidate=bool(i))
            for i, solver in enumerate((args.baseline_solver, args.solver))
        )
        before["identical"] = before["solved"]
        after["identical"] = int(
            bool(before["solved"])
            and before["commands_sha256"] == after.get("commands_sha256")
        )
        if args.objects:
            before["same_objects"] = before["solved"]
            after["same_objects"] = int(
                bool(before["solved"])
                and before["objects_sha256"] == after.get("objects_sha256")
            )
        return before, after

    with ThreadPoolExecutor(max_workers=2) as pool:
        pairs = tqdm(pool.map(pair, cases.values()), total=len(cases), unit="pair")
        return tuple(dict(zip(cases, rows, strict=True)) for rows in zip(*pairs))


def summarize(cases, before, after):
    """Report total work and identify mismatched or failing cases."""
    summary = {}
    errors = {}
    for name, (game, _) in cases.items():
        a, b = before[name], after[name]
        row = summary.setdefault(
            game,
            {
                "cases": 0,
                "identical": 0,
                "matched_work": 0,
                "solved": [0, 0],
                "length": [0, 0],
                "probes": [0, 0],
            },
        )
        if "same_objects" in b:
            row["same_objects"] = row.get("same_objects", 0) + b["same_objects"]
        row["cases"] += 1
        row["identical"] += b["identical"]
        row["matched_work"] += int(bool(b["solved"]) and b["probes"] == a["probes"])
        for index, r in enumerate((a, b)):
            for key in ("solved", "length", "probes"):
                row[key][index] += r[key] or 0
        if not b.get("same_objects", b["identical"]) or a["probes"] != b["probes"]:
            errors[name] = [a, b]
    return {"summary": summary, "differences": errors}


def score(args):
    """Resume an unchanged campaign or register one exact paired comparison."""
    if args.seeds < 1:
        raise ValueError("positive seed count required")
    cases = {f"{g}-{s}": (g, s) for g in ENDINGS for s in range(1, args.seeds + 1)}
    plan = freeze(args, cases)
    args.study.mkdir(mode=0o700, parents=True, exist_ok=True)
    path = args.study / "plan.json"
    if path.exists() and path.read_bytes() != encode(plan):
        raise ValueError("changed study inputs")
    path.write_bytes(encode(plan))
    base, arm = plan["policies"]
    with Ledger(args.study / "study.sqlite") as ledger:
        study = ledger.register(path, base)
        if ledger.resume(study).remaining:
            before, after = compare(args, plan, cases)
            if plan != freeze(args, cases):
                raise ValueError("inputs changed during evaluation")
            summary = summarize(cases, before, after)
            ok = all(r["solved"] for group in (before, after) for r in group.values())
            gate = {
                "key": "replay",
                "verdict": "pass" if ok else "fail",
                "witnesses": ["/native/report"],
            }
            lease = ledger.ask(study, [{"arm": arm, "source": "explore"}])
            exact_bundle(
                args.study / arm,
                plan,
                base,
                arm,
                pair_rows(before, after, metrics(args)),
                [gate],
                {"before": before, "after": after, "report": summary},
                witnesses=native_witnesses(cases, metrics(args)),
            )
            ledger.ingest(args.study / arm, token=lease["token"])
        result = ledger.show(study)
        result.update(
            ledger.explain(study, arm, gate="replay")["witnesses"]["/native/report"]
        )
        return result


def main(argv=None):
    """Run seeds one through the supplied inclusive maximum for each story."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("--baseline-solver", type=Path, required=True)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--plans", type=Path)
    checks = parser.add_mutually_exclusive_group()
    checks.add_argument("--objects", action="store_true")
    checks.add_argument("--outcomes", action="store_true")
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    parser.add_argument("--seeds", type=int, default=100)
    print(json.dumps(score(parser.parse_args(argv))))


if __name__ == "__main__":
    main()

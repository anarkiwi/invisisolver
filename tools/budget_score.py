"""Replay frozen autonomous searches and compare solution progress offline."""

import argparse
from bisect import bisect_left
from collections import defaultdict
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

from tools import model, panel, repair_study, world

GAMES = ("planetfall", "zork1", "suspended")
ARMS = ("forward", "bidirectional")
WORK = ("probes", "expanded", "retained", "elapsed_ms", "peak_kib", "depth")
NATIVE = (
    "backward",
    "max_joins",
    "predicted",
    "matched",
    "duplicates",
    "remaining",
    "max_goals",
    "goal_count",
)
METRICS = {
    "solved": "max",
    "length": "min",
    "probes": "min",
    "matched": "max",
    "longest": "max",
    "prefix": "max",
    "locations": "max",
    "expanded": "min",
    "retained": "min",
    "elapsed_ms": "min",
    "peak_kib": "min",
    "depth": "max",
}


def events(turns):
    """Ignore empty turns and compare complete object deltas, including old values."""
    for turn, changes in enumerate(turns, 1):
        event = frozenset(
            (k, a, b) for k, a, b in changes if k.startswith(("parent:", "attribute:"))
        )
        if event:
            yield turn, event


def progress(reference, replay):
    """Sparse longest common subsequence and contiguous runs on changed turns."""
    postings = defaultdict(list)
    for j, (_, event) in enumerate(reference):
        postings[event].append(j)
    paths, runs = [], {}
    longest = prefix = 0
    for event_id, (turn, event) in enumerate(replay):
        if prefix < len(reference) and reference[prefix][1] == event:
            prefix += 1
        next_runs = {}
        for j in reversed(postings[event]):
            next_runs[j] = runs.get(j - 1, 0) + 1
            longest = max(longest, next_runs[j])
            i = bisect_left(paths, j, key=lambda path: path[2])
            link = (event_id, turn, j, paths[i - 1] if i else None)
            if i == len(paths):
                paths.append(link)
            elif j < paths[i][2]:
                paths[i] = link
        runs = next_runs
    return {
        "longest": longest,
        "prefix": prefix,
        "reference_events": len(reference),
        **islands(reference, paths[-1] if paths else None),
    }


def islands(reference, node):
    """Group consecutive matches in both event streams along the chosen LCS."""
    alignment = []
    count = 0
    next_pair = None
    while node:
        event_id, turn, j, node = node
        count += next_pair != (event_id + 1, j + 1)
        next_pair = (event_id, j)
        alignment.append([turn, reference[j][0]])
    alignment.reverse()
    return {
        "matched": len(alignment),
        "islands": count,
        "alignment": alignment,
        "deepest": alignment[-1][1] if alignment else 0,
    }


def verify(vm, story, commands):
    """Check the ending and score in an independent interpreter."""
    result = subprocess.run(
        [vm, "-m", "-p", "-s", "1", story],
        input="\n".join(commands) + "\n",
        text=True,
        capture_output=True,
        timeout=60,
        check=True,
    )
    return all(
        m in result.stdout for m in repair_study.markers(repair_study.digest(story))
    )


def compare(story, hand, fidelity, turns):
    """Collect hand-required actor locations visited during the verified replay."""
    data = story.read_bytes()
    if (
        hand["story"] != list(data[2:4] + data[18:24] + data[28:30])
        or hand["seed"] != 1
        or fidelity["inputs"]["story"] != repair_study.digest(story)
    ):
        raise ValueError("mismatched oracle")
    required = {(f"parent:{o}", v) for r in hand["rules"] for o, v in r["locations"]}
    state = {k: v["initial"] for k, v in world.inventory(data).items()}
    state.update((k, b) for k, _, b in model.deltas(turns[0]))
    visited = required.intersection(state.items())
    deltas = [list(model.deltas(t)) for t in turns[1:]]
    visited.update((k, b) for row in deltas for k, _, b in row if (k, b) in required)
    reference = list(
        events(r["main"]["deltas"] for r in fidelity["seeds"]["1"]["turns"])
    )
    return {
        "locations": len(visited),
        "required_locations": len(required),
        **progress(reference, events(deltas)),
    }


def measure(args, game, arm):
    """Only read oracle data after the corresponding native search is complete."""
    story = args.target / f"{game}.z3"
    report = json.loads((args.study / arm / f"{game}.json").read_bytes())
    manifest = json.loads((args.study / "manifest.json").read_bytes())
    commands = report["commands"]
    if (
        report["story_sha256"] != repair_study.digest(story)
        or manifest["arms"] != list(ARMS)
        or manifest["seed"] != 1
    ):
        raise ValueError("changed study manifest or story")
    if (
        (report["seed"], report["arm"], report["seconds"])
        != (manifest["seed"], arm, manifest["seconds"])
        or report["matched"] > report["predicted"]
        or len(commands) > report["depth"]
        or any(report[k] < 0 for k in WORK + NATIVE)
    ):
        raise ValueError("inconsistent native result")
    solved = report["win"] and verify(args.vm, story, commands)
    turns = panel.replay_trace(args.solver, story, 1, commands)
    hand = json.loads(
        (args.target / "quality-panel" / game / "recover.rules").read_bytes()
    )
    fidelity = json.loads((args.target / f"fidelity-{game}.json").read_bytes())
    return {
        "solved": int(solved),
        "length": len(commands) if solved else None,
        "terminal_pc": report["win"],
        "native": {k: report[k] for k in NATIVE},
        "replayed": len(turns) - 1,
        **{k: report[k] for k in WORK},
        **compare(story, hand, fidelity, turns),
    }


def plan_for(args, sources=None, extra=()):
    """Bind the replay executable, native runs, study manifest and oracle bytes."""
    if sources is None:
        sources = {arm: (args.study, arm) for arm in ARMS}
    files = [args.solver, args.vm, Path(__file__), *extra]
    files.extend(root / "manifest.json" for root, _ in sources.values())
    stories = {}
    for game in GAMES:
        stories[game] = repair_study.digest(args.target / f"{game}.z3")
        files.extend(
            [
                args.target / "quality-panel" / game / "recover.rules",
                args.target / f"fidelity-{game}.json",
            ]
        )
        files.extend(root / arm / f"{game}.json" for root, arm in sources.values())
    plan = exact_plan(
        GAMES,
        METRICS,
        roles={
            k: "diagnostic" for k in METRICS if k not in ("solved", "length", "probes")
        },
        paired={"length": "solved", "probes": "solved"},
        censored=True,
    )
    plan.update(
        project="invisisolver",
        scope="development",
        budget=1,
        units=sorted(stories.values()),
        gates=["replay"],
        policies=list(sources),
        stories=stories,
    )
    plan["protocol"].update(
        pystoneburner=version("pystoneburner"),
        inputs={str(f): repair_study.digest(f) for f in files},
    )
    return plan


def score_pair(out, plan, evaluate, *, cases=None, metrics=None):
    """Record paired measurements once and reopen matching completed evidence."""
    cases = GAMES if cases is None else cases
    metrics = METRICS if metrics is None else metrics
    out.mkdir(mode=0o700, exist_ok=True)
    path = out / "plan.json"
    if path.exists() and path.read_bytes() != encode(plan):
        raise ValueError("changed scoring inputs")
    path.write_bytes(encode(plan))
    base, arm = plan["policies"]
    with Ledger(out / "study.sqlite") as ledger:
        study = ledger.register(path, base)
        if ledger.resume(study).remaining:
            before, after = [
                {
                    game: evaluate(game, policy)
                    for game in tqdm(cases, desc=policy, unit="case")
                }
                for policy in plan["policies"]
            ]
            lease = ledger.ask(study, [{"arm": arm, "source": "explore"}])
            exact_bundle(
                out / arm,
                plan,
                base,
                arm,
                pair_rows(before, after, metrics),
                [
                    {
                        "key": "replay",
                        "verdict": "pass",
                        "witnesses": ["/native/before", "/native/after"],
                    }
                ],
                {"before": before, "after": after},
                witnesses=native_witnesses(cases, metrics),
            )
            ledger.ingest(out / arm, token=lease["token"])
        result = ledger.show(study)
        details = ledger.explain(study, arm, gate="replay")["witnesses"]
        result.update({base: details["/native/before"], arm: details["/native/after"]})
        return result


def score(args):
    """Compare forward search with backward guidance in one native study."""
    return score_pair(
        args.study / "scoring",
        plan_for(args),
        lambda game, arm: measure(args, game, arm),
    )


def parser_for(description):
    """Use the same release and interpreter options for all timed comparisons."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("study", type=Path)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    return parser


def main(argv=None):
    """Print the ledger verdict and replay-based progress."""
    print(json.dumps(score(parser_for(__doc__).parse_args(argv))))


if __name__ == "__main__":
    main()

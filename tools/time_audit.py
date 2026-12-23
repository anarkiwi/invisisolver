"""Compare clock-guided and original bidirectional VM searches after both runs."""

import argparse
import json
from pathlib import Path

from tools import budget_score, model, panel, repair_study

COUNTERS = (
    "eclasses",
    "enodes",
    "iterations",
    "macros",
    "wait_probes",
    "boundaries",
    "divergences",
    "temporal_splits",
    "timer_rows",
)


def frozen_input(manifest, name):
    """Require the original bytes of each model participating in the comparison."""
    paths = [Path(p) for p in manifest["inputs"] if Path(p).name == name]
    if (
        len(paths) != 1
        or repair_study.digest(paths[0]) != manifest["inputs"][str(paths[0])]
    ):
        raise ValueError(f"changed or missing search input {name}")
    return paths[0]


def check_protocol(args):
    """Hold stories, vocabulary order, rules, seeds and budgets fixed."""
    runs = [
        json.loads((p / "manifest.json").read_bytes())
        for p in (args.baseline, args.study)
    ]
    if runs[0]["seconds"] != runs[1]["seconds"] or any(
        run["games"] != list(budget_score.GAMES)
        or run["seed"] != 1
        or run["arms"] != list(budget_score.ARMS)
        for run in runs
    ):
        raise ValueError("incompatible search protocol")
    for game in budget_score.GAMES:
        before, after = [
            json.loads(frozen_input(run, f"{game}.json").read_bytes()) for run in runs
        ]
        after.pop("timers")
        if before != after or before["story_sha256"] != repair_study.digest(
            args.target / f"{game}.z3"
        ):
            raise ValueError(f"changed search model for {game}")


def diagnostics(args, game, report):
    """Independently verify the event boundary and subsequent room transition."""
    scores = {k: report[k] for k in COUNTERS}
    event, move = report["first_event"], report["first_move"]
    expected = {tuple(change) for change in report["first_event_changes"]}
    if move and (
        not event or len(move) != len(event) + 1 or move[: len(event)] != event
    ):
        raise ValueError("invalid event prefix")
    if any(v < 0 for v in scores.values()) or bool(event) != bool(expected):
        raise ValueError("inconsistent clock evidence")
    if event:
        story = args.target / f"{game}.z3"
        turns = panel.replay_trace(args.solver, story, 1, move or event)
        if not expected.issubset(model.deltas(turns[len(event)])):
            raise ValueError("event replay mismatch")
        if move:
            rooms = [
                new for field, _, new in model.deltas(turns[-1]) if field == "global:0"
            ]
            if len(rooms) != 1:
                raise ValueError("no verified room change")
            control = panel.replay_trace(args.solver, story, 1, event[:-1] + move[-1:])
            if any(k == "global:0" for k, _, _ in model.deltas(control[-1])):
                raise ValueError("exit already traversable before event")
            scores["destination"] = rooms[0]
    return dict(
        scores,
        first_event=event,
        first_move=move,
        first_event_changes=report["first_event_changes"],
    )


def score(args):
    """Preserve the incumbent replay protocol and attach extra VM witnesses."""
    check_protocol(args)
    arm = "bidirectional"
    sources = {arm: (args.baseline, arm), "eqsat": (args.study, arm)}
    plan = budget_score.plan_for(args, sources, [Path(__file__)])

    def evaluate(game, policy):
        study = sources[policy][0]
        config = argparse.Namespace(**{**vars(args), "study": study})
        result = budget_score.measure(config, game, arm)
        if policy == "eqsat":
            report = json.loads((study / arm / f"{game}.json").read_bytes())
            result["time"] = diagnostics(config, game, report)
        return result

    return budget_score.score_pair(args.study / "time-scoring", plan, evaluate)


def main(argv=None):
    """Compare two matched search manifests and emit the Stoneburner decision."""
    parser = budget_score.parser_for(__doc__)
    parser.add_argument("--baseline", type=Path, default=Path("target/deadline/panel"))
    print(json.dumps(score(parser.parse_args(argv))))


if __name__ == "__main__":
    main()

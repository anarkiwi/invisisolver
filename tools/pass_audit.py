"""Audit inferred predicates against an independent panel replay."""

import argparse
from hashlib import sha256
import json
from pathlib import Path

from tools import model, panel, world


def matches(fields, predicates):
    """Find each backward demand's first and subsequent false-to-true turns."""
    for predicate in predicates:
        field = fields.get(predicate["field"])
        if predicate["backward"] is None or not field or "initial" not in field:
            continue
        values = set(predicate["values"])
        exclude = predicate["exclude"]
        boot = field["initial"]
        turns = []
        for turn, before, after in field.get("changes", ()):
            if turn == 0:
                boot = after
            elif (before in values) == exclude and (after in values) != exclude:
                turns.append(turn)
        yield {
            **predicate,
            "group": "backward_only" if predicate["forward"] is None else "joined",
            "boot": (boot in values) != exclude,
            "first": turns[0] if turns else None,
            "turns": turns,
        }


def audit(story, report, evidence, seed, solver):
    """Replay the selected solved panel row after validating the inference input."""
    data = story.read_bytes()
    digest = sha256(data).hexdigest()
    if report["story_sha256"] != digest or report["seed"] != seed:
        raise ValueError("inference story or seed mismatch")
    row = evidence["native"]["after"].get(f"seed-{seed}")
    if not row or not row["solved"] or row["length"] != len(row["commands"]):
        raise ValueError("missing or incomplete solved panel row")
    turns = panel.replay_trace(solver, story, seed, row["commands"])
    fields = world.inventory(data)
    model.observe(fields, {"turns": turns})
    rows = list(matches(fields, report["predicates"]))
    groups = {}
    for group in ("joined", "backward_only"):
        selected = [r for r in rows if r["group"] == group]
        groups[group] = {
            "predicates": len(selected),
            "boot": sum(r["boot"] for r in selected),
            "matched": sum(r["first"] is not None for r in selected),
            "turns": sorted({t for r in selected for t in r["turns"]}),
        }
    return {
        "story_sha256": digest,
        "seed": seed,
        "commands": row["length"],
        "groups": groups,
        "matches": rows,
    }


def main(argv=None):
    """Emit private command indices without copying the walkthrough."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("story", "report", "evidence"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    report = json.loads(args.report.read_bytes())
    evidence = json.loads(args.evidence.read_bytes())
    print(json.dumps(audit(args.story, report, evidence, args.seed, args.solver)))


if __name__ == "__main__":
    main()

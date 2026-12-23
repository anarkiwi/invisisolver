"""Replay reversed local pairs to test which order constraints can be relaxed."""

import argparse
import json
from pathlib import Path
import subprocess
from tempfile import NamedTemporaryFile

from tqdm import tqdm

from tools import constraints, repair_study, panel
from tools.endings import PANEL


def matches(story, trial, expected):
    """Confirm each moved operator still performs its masked object writes."""
    with NamedTemporaryFile(dir=story.parent, mode="w", encoding="utf8") as stream:
        stream.write("\n".join(trial) + "\n")
        stream.flush()
        ir = json.loads(
            subprocess.check_output(
                [
                    "target/release/invisisolver",
                    story,
                    "--ir",
                    "--seed=1",
                    f"--trace={stream.name}",
                ],
                stderr=subprocess.PIPE,
            )
        )
    turns = ir["trace"]["turns"]
    if len(turns) != len(trial) + 1 or ir["trace"]["checks"]["mismatches"]:
        raise ValueError("incomplete intervention trace")
    for i, effects in expected:
        actual = list(panel.changes(turns[i + 1]))
        for effect in effects:
            if effect not in actual:
                return False
    return True


def moved_writes(writes, index, end):
    """Track expected effects through an insertion in the reference sequence."""
    first, last = sorted((index, end))
    order = list(range(first, last + 1))
    order.insert(end - first, order.pop(index - first))
    return [(i, writes[old]) for i, old in enumerate(order, first) if old in writes]


def probe(model, commands, verify, check=None):
    """Measure single reversals separately before testing their joint schedule."""
    pairs = list(constraints.reversals(model["rules"], commands))
    positions = constraints.positions(model["rules"], commands)
    writes = {
        positions[r["id"]]: r["changes"] for r in model["rules"] if r["id"] in positions
    }
    outcomes = []
    for index, end, left, right in tqdm(pairs, unit="pair"):
        trial = commands.copy()
        trial.insert(end, trial.pop(index))
        won = verify(trial)
        consistent = None
        if won and check:
            consistent = check(trial, moved_writes(writes, index, end))
        outcomes.append(
            {
                "index": index,
                "end": end,
                "from": left,
                "to": right,
                "won": won,
                "consistent": consistent,
            }
        )
    return outcomes


def main(argv=None):
    """Only training seed one supplies evidence for removing precedence."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args(argv)
    model = json.loads(args.model.read_text(encoding="utf8"))
    sample = json.loads(args.evidence.read_text(encoding="utf8"))["native"]["after"][
        "seed-1"
    ]
    markers = PANEL.get(repair_study.digest(args.story))

    def verify(commands):
        return repair_study.replay(
            "/usr/games/dfrotz",
            args.story,
            1,
            commands,
            *([markers[1:]] if markers else []),
        )[0]

    if not sample["solved"] or not verify(sample["commands"]):
        raise ValueError("unverified reference")
    rows = probe(
        model,
        sample["commands"],
        verify,
        lambda trial, expected: matches(args.story, trial, expected),
    )
    pairs = [(r["from"], r["to"]) for r in rows if r["won"] and r["consistent"]]
    relaxed = constraints.relax(model, pairs)
    args.output.write_text(json.dumps(relaxed), encoding="utf8")
    print(json.dumps(rows))


if __name__ == "__main__":
    main()

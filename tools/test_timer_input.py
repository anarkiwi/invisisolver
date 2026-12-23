"""Compare static timer declarations with unmodified waiting replays."""

import json
import subprocess
from pathlib import Path

import pytest

from tools import panel, timer_input, budget_run, world
from tools.zil import word


def _snapshots(story, turns, cells):
    data = bytearray(story.read_bytes())
    snapshots = []
    for turn in turns:
        for offset, value in turn["bytes"]:
            data[offset] = value
        snapshots.append(
            {
                2 * word(data, c["callback"]): word(data, c["countdown"])
                for c in cells
                if word(data, c["enabled"])
            }
        )
    return snapshots


def test_no_dispatcher():
    """An empty program cannot identify a timer queue."""
    assert not timer_input.rows({"functions": {}}, b"")


@pytest.mark.parametrize(
    "game,count,step,threshold",
    [("planetfall", 40, 40, 1), ("zork1", 30, 3, 0), ("suspended", 30, 3, 0)],
)
def test_wait(game, count, step, threshold, capsys):
    """Read concrete rows before and after the first WAIT in each release."""
    story = Path(f"target/{game}.z3")
    solver = Path("target/release/invisisolver")
    timer_input.main([str(story)])
    cells = json.loads(capsys.readouterr().out)
    assert len(cells) == count
    assert {(c["step"], c["threshold"]) for c in cells} == {(step, threshold)}
    waits = 8 if game == "planetfall" else 1
    turns = panel.trace_report(solver, story, 1, ["wait"] * waits, ["--prompt-bytes"])[
        "turns"
    ]
    snapshots = _snapshots(story, turns, cells)
    before, after = snapshots[0], snapshots[1]
    assert any(after.get(k) == (v - step) % 65536 for k, v in before.items())
    if game == "planetfall":
        assert 30308 not in before
        assert [row[30308] for row in snapshots[1:8]] == [
            281,
            241,
            201,
            161,
            121,
            81,
            41,
        ]
        assert snapshots[8][30308] == 65535
        assert any(row["id"] == 182 and 11 in row["set"] for row in turns[8]["objects"])


def test_clock_bridge(tmp_path):
    """Compare wait-only projection with a clock-guided exit from boot."""
    story = Path("target/planetfall.z3")
    solver = Path("target/release/invisisolver")
    commands = [
        {"text": "wait", "objects": [], "rules": []},
        {"text": "in", "objects": [], "rules": [0]},
    ]
    case = {
        "story_sha256": budget_run.digest(story),
        "pc": 0,
        "fields": world.inventory(story.read_bytes()),
        "goal": {"global:0": 167},
        "commands": commands,
        "rules": [
            {
                "exit": "property:56:21",
                "guards": [["parent:52", [56], True]],
                "effects": {"global:0": 167, "parent:52": 167},
            }
        ],
    }
    path = tmp_path / "model.json"

    def trial():
        path.write_text(json.dumps(case), encoding="utf8")
        return json.loads(
            subprocess.check_output(
                [solver, story, "--budget-search", path, "forward", "2", "1"],
                timeout=10,
            )
        )

    original = trial()
    assert original["max_goals"] == 0 and original["remaining"] == 0
    case["timers"] = timer_input.extract(story, solver)
    result = trial()
    assert result["max_goals"] == 1
    assert result["macros"] and result["temporal_splits"]
    assert result["first_event_changes"] == [["attribute:182:11", 0, 1]]
    assert result["first_move"] == ["wait"] * 8 + ["in"]

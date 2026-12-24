"""Exercise acquisition inference with the shipped story and no solution input."""

import json
from pathlib import Path
import subprocess
import sys

import pytest

from tools import access, puzzle_ir, puzzle_study

SOLVER = Path("target/release/invisisolver")
STORY = Path("target/planetfall.z3")
TASK = Path("tests/puzzles/planetfall.json")


def test_compiled_search(tmp_path, monkeypatch, capsys):
    """Recover the dependency chain and confirm all credited predicates by replay."""
    monkeypatch.setattr(sys, "argv", ["puzzle_ir", str(STORY), str(TASK)])
    puzzle_ir.main()
    compiled = json.loads(capsys.readouterr().out)
    assert compiled["goals"] == json.loads(TASK.read_bytes())["goals"]
    rules = compiled["inference"]
    assert {f["parent"][0] for f in rules["supports"]} == {12, 94, 141}
    assert any(88 in targets for _, targets in rules["bindings"]["94"])
    assert rules["loads"] == [
        {"actor": 52, "target": 104, "excluded": 12, "property": 15, "limit": 75}
    ]
    task = tmp_path / "task.json"
    task.write_text(json.dumps(compiled), encoding="utf8")
    command = [SOLVER, STORY, "--puzzles", task, "inferred", "40000", "512", "1"]
    result = json.loads(subprocess.check_output(command))
    hits = puzzle_study.checkpoints(
        SOLVER, STORY, 1, result["commands"], compiled["goals"]
    )
    assert "ladder" in hits and hits.keys() == set(result["achieved"])
    rules["loads"][0]["property"] = 0
    task.write_text(json.dumps(compiled), encoding="utf8")
    assert subprocess.run(command, check=False).returncode != 0


def test_no_dependency_without_target(monkeypatch):
    """Removing the gated goal must remove the inferred supports."""
    task = json.loads(TASK.read_bytes())
    task["goals"].pop("ladder")
    compiled = puzzle_ir.compile_task(STORY, SOLVER, task)
    assert not any(compiled["inference"].values())
    monkeypatch.setattr(
        puzzle_ir.dispatch, "expand", lambda *_: ({"story_sha256": "wrong"}, {})
    )
    with pytest.raises(ValueError, match="story mismatch"):
        puzzle_ir.compile_task(STORY, SOLVER, task)


def test_access_panel(tmp_path, monkeypatch, capsys):
    """Both arms score the same goals after route selection and independent replay."""
    compiled = puzzle_ir.compile_task(STORY, SOLVER, json.loads(TASK.read_bytes()))
    assert compiled["access"]["requires"] == {"125": [12, 141], "12": [94]}
    (tmp_path / "planetfall.json").write_text(json.dumps(compiled), encoding="utf8")
    monkeypatch.setattr(puzzle_study.plan_study, "ENDINGS", {"planetfall": ("won",)})
    puzzle_study.main(
        [
            str(tmp_path / "panel"),
            "--access",
            "--tasks",
            str(tmp_path),
            "--seeds",
            "1",
            "--match-work",
            "--probes",
            "20000",
            "--vm",
            str(SOLVER),
        ]
    )
    report = json.loads(capsys.readouterr().out)
    base = report["inferred"]["planetfall-1"]
    candidate = report["access"]["planetfall-1"]
    assert candidate["probes"] == base["probes"]
    assert set(candidate["achieved"]) == set(base["achieved"]) | {"ladder"}
    assert "ladder" in base["missing"]


def test_dynamic_guards():
    """Fold direction-dependent guards without freezing live attributes."""
    test = {
        "field": "global:82",
        "direction": 25,
        "op": "eq_any",
        "values": [29],
        "truth": True,
    }
    assert access.fold_test(test, 1) is False
    assert access.fold_test(dict(test, parser=True), 1) is None
    assert access.fold_test({"field": "array:2:4:2", "op": "zero"}, 1) is None
    assert access.fold_test(
        {"field": "attribute:4:11", "op": "zero", "truth": False}, 1
    ) == {"attribute": [4, 11, True]}

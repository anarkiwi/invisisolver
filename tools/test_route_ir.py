"""Check endpoint-only recovery, ambiguity and guarded plan substitution."""

import json
import sys

import pytest

from tools import plan_study, route_ir


def test_layers():
    """Count parallel edges and paths that merge before the final room."""
    edges = {1: [(2, "e"), (3, "n")], 2: [(4, "s")], 3: [(4, "e")], 4: [(5, "u")]}
    assert route_ir.recover(edges, 1, 5, 3) == ("ambiguous", [])
    assert route_ir.recover(edges, 1, 5, 2) == ("disconnected", [])
    assert route_ir.recover(edges, 2, 5, 2) == ("unique", ["s", "u"])
    assert route_ir.recover({1: [(2, "e"), (2, "w")]}, 1, 2, 1) == ("ambiguous", [])
    changes, rows = route_ir.replacements(edges, [[2, 5, 2, 1], [4, 5, 1, 2]])
    assert not changes and all(row["status"] == "repeated" for row in rows)


def test_barrier():
    """A callback can hide the true path even when a static detour exists."""
    row = {
        "commands": ["go down", "s", "take", "n"],
        "guide_steps": [[0, 0, 1, 2], [1, 1, 2, 3], [2, 2, 3, 3], [3, 3, 3, 4]],
    }
    edges = {1: [(5, "e")], 5: [(3, "n")], 2: [(3, "s")], 3: [(4, "n")]}
    spans = route_ir.segments(row, {"1": ["down", "s", "n"]}, edges)
    assert spans == [[1, 2, 1, 0], [2, 3, 1, 1], [3, 4, 1, 3]]
    assert route_ir.replacements(edges, spans)[0] == {1: "s", 3: "n"}
    body = [{"guarded": [0, 4, "won"]}]
    result = route_ir.rewrite({"main": [{"choose": [body]}]}, {1: "s"})
    assert result["main"][0]["choose"][0] == [
        {"guarded": [0, 1, "won"]},
        {"command": "s"},
        {"require": ["won", "generated move failed"]},
        {"guarded": [2, 4, "won"]},
    ]


def test_compile(tmp_path, monkeypatch):
    """Synthesize from binary labels even when the demonstration uses aliases."""
    dest = tmp_path / "plans"
    monkeypatch.setattr(sys, "argv", ["route_ir", str(dest), "--target", str(tmp_path)])
    monkeypatch.setattr(plan_study, "ENDINGS", {"demo": ()})
    (tmp_path / "demo.z3").write_bytes(b"fixture")
    monkeypatch.setattr(
        route_ir.world,
        "inventory",
        lambda _: {
            "property:1:31": {"width": 1, "initial": 2},
            "property:2:31": {"width": 1, "initial": 3},
        },
    )
    replies = iter(
        [
            {"main": [{"route": [0, 2]}]},
            {
                "guide_steps": [[0, 0, 1, 2], [1, 1, 2, 3]],
                "commands": ["fore", "fore"],
                "plan_stats": {"retained_commands": 2},
            },
            {"grammar": {"directions": {"31": ["f", "fore", "n"]}}},
        ]
    )
    monkeypatch.setattr(plan_study, "invoke", lambda cmd: json.dumps(next(replies)))
    route_ir.main()
    path = dest / "demo.json"
    assert json.loads(path.read_bytes())["main"] == [{"command": "n"}] * 2
    assert json.loads((dest / "audit.json").read_bytes())["demo"]["removed"] == 2
    monkeypatch.setattr(plan_study, "invoke", lambda cmd: '{"plan_sha256":"other"}')
    with pytest.raises(ValueError, match="wrong replacement"):
        plan_study.run_plan(
            "solver", ("story", "guide"), ("demo", 1), dest, {str(path): "expected"}
        )

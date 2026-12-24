"""Exercise room interfaces and inventory regression from boot."""

import json
from pathlib import Path
from types import SimpleNamespace
import pytest

from tools import location_events, location_ir, location_plan
from tools.location_plan import Arc, Table


def test_revisit():
    """A shorter approach loses the carried tool before the gate."""
    table = Table(
        [
            Arc(1, 2, {}),
            Arc(2, 2, {"effects": {"tool": 1}}),
            Arc(2, 1, {"effects": {"tool": 0}}),
            Arc(2, 3, {}),
            Arc(3, 1, {}),
            Arc(1, 4, {"guards": [["tool", [1], True]]}),
        ],
        {"tool": 0},
    )
    assert table.solve(1, 4, [], 1)["status"] == "bounded"
    assert table.solve(1, 4, [], 20)["path"] == [0, 1, 3, 4, 5]
    assert table.solve(1, 4, [("tool", [2], True)], 20)["status"] == "outside domains"
    assert table.solve(1, 5, [], 20)["status"] == "exhausted"
    with pytest.raises(ValueError):
        Table([Arc(1, 2, {}, cost=-1)], {})
    assert not location_plan.subset((), (("tool", {1}),))


def test_rift(capsys):
    """Discover the gate chain from story IR and verify transport in the VM."""
    location_ir.main(["target/planetfall.z3", "78302", "--room", "106"])
    report = json.loads(capsys.readouterr().out)
    assert report["replay"]["status"] == "predicates reached"
    assert set(report["replay"]["unloaded"]) == {94, 141}
    transits = [
        (s["source"], s["target"], carry)
        for s, carry in zip(report["steps"], report["carry_before"])
        if s["source"] != s["target"] and carry
    ]
    assert (232, 9, [94]) in transits
    assert (50, 70, [12]) in transits
    assert (187, 217, [104]) in transits
    assert report["steps"][-1]["target"] == 106


def test_early_termination(monkeypatch):
    """Preserve the last prompt when a timed event ends the game."""

    def trace(_solver, _story, _seed, commands):
        if len(commands) > 2:
            raise ValueError("no prompt")
        return commands

    monkeypatch.setattr(location_events.panel, "replay_trace", trace)
    args = SimpleNamespace(seed=1, story=None, solver=None, wait_limit=3)
    assert location_events.observe(args, ["enter"]) == ["enter", "wait"]


def test_elevator_calls():
    """Reach both cars by pressing independent local buttons and waiting."""
    args = SimpleNamespace(
        story=Path("target/planetfall.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
        output=78302,
        wait_limit=16,
        limit=10000,
    )
    compiler, arcs, target, _ = location_ir.build(args)
    table, coverage = location_ir.discover(args, compiler, arcs, target)
    for room, button, callback in [
        (234, "push blue button", 70132),
        (93, "push red button", 70180),
    ]:
        assert room in coverage["reachable"]
        result = location_ir.solve(args, compiler, table, room, [])
        assert result["replay"]["status"] == "predicates reached"
        (call,) = [a for a in result["steps"] if a["rule"].get("callback") == callback]
        assert call["source"] == call["target"] == 35
        assert call["commands"][0] == button
        assert set(call["commands"][1:]) == {"wait"}
        assert call["cost"] == len(call["commands"])

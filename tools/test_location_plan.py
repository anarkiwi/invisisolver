"""Exercise room interfaces and inventory regression from boot."""

from copy import copy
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


def test_rift(planetfall):
    """Discover the gate chain from story IR and verify transport in the VM."""
    args, compiler, table, _ = planetfall
    report = location_ir.solve(args, cold(compiler), table, 106, [])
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


@pytest.fixture(scope="module", name="planetfall")
def planetfall_fixture():
    """Share one IR and discovery pass across cold and warm searches."""
    args = SimpleNamespace(
        story=Path("target/planetfall.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
        output=78302,
        wait_limit=16,
        limit=10000,
    )
    compiler, arcs, _, _ = location_ir.build(args)
    table, coverage = location_ir.discover(args, compiler, arcs)
    return args, compiler, table, coverage


def cold(compiler):
    """Check the underlying symbolic route independently of cached arrivals."""
    fresh = copy(compiler)
    fresh.arrivals = location_plan.Arrivals(compiler.initial)
    return fresh


def test_elevator_calls(planetfall):
    """Reach both cars by pressing independent local buttons and waiting."""
    args, compiler, table, coverage = planetfall
    for room, button, callback in [
        (234, "push blue button", 70132),
        (93, "push red button", 70180),
    ]:
        assert room in coverage["reachable"]
        result = location_ir.solve(args, cold(compiler), table, room, [])
        assert result["replay"]["status"] == "predicates reached"
        (call,) = [a for a in result["steps"] if a["rule"].get("callback") == callback]
        assert call["source"] == call["target"] == 35
        assert call["commands"][0] == button
        assert set(call["commands"][1:]) == {"wait"}
        assert call["cost"] == len(call["commands"])


def test_cached_arrivals():
    """Accept unrelated changes but never combine mutually exclusive arrivals."""
    state = {"ladder": 0, "card": 0, "clock": 0}
    cache = location_plan.Arrivals(state)
    cache.remember(1, ["take card"], {"card": 1})
    cache.remember(1, ["get ladder", "deploy"], {"ladder": 1, "clock": 3})
    table = Table(
        [
            Arc(1, 2, {"guards": [("ladder", [1], True)]}),
            Arc(3, 3, {"effects": {"ladder": 1, "card": 1}}),
        ],
        state,
    )
    hit = table.solve(0, 2, [], 10, cache)
    assert hit["prefix"].commands == ("get ladder", "deploy")
    assert hit["cost"] == 3
    assert table.solve(0, 2, [("card", [1], True)], 10, cache)["status"] == "exhausted"


@pytest.mark.parametrize(
    "room,card,callback", [(114, "lower", 70562), (168, "upper", 70524)]
)
def test_ride(planetfall, room, card, callback):
    """Reuse a verified authorization history and complete the ride from boot."""
    args, compiler, table, coverage = planetfall
    result = location_ir.solve(args, compiler, table, room, [])
    assert result["replay"]["status"] == "predicates reached"
    assert result["reused"] > 0
    assert any(card + " card thru slot" in cmd for cmd in result["replay"]["commands"])
    assert any(
        p["callback"] == callback and p["status"] == "observed" and p["reused"]
        for p in coverage["probes"]
    )

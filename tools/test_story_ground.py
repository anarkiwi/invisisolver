"""Check grounding against story code and changing runtime requests."""

from argparse import Namespace
from pathlib import Path

import pytest

from tools import location_ir, location_plan, story_cycle, story_ground, story_win


def test_receivers():
    """Moving a handler result changes its pickup site independently of its tool."""
    args = Namespace(
        story=Path("target/zork1.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
        wait_limit=16,
    )
    compiler, arcs, _, ir = location_ir.compile_story(args)
    story_win.constraints(compiler, ir, {"room": 244, "guards": []}, arcs)

    def sites(key, value):
        return [a for a in arcs if a.rule.get("effects", {}).get(key) == value]

    assert any(
        a.source == 178 and any(k == "access:236" for k, _, _ in a.rule["guards"])
        for a in sites("global:14", 1)
    )
    assert any(a.source == 5 for a in sites("parent:133", 238))
    assert any(
        ("attribute:207:11", [1], True) in a.rule["guards"]
        for a in sites("parent:60", 207)
    )
    compiler.index.functions[63630]["defs"]["5"]["args"][0]["word"] = 87
    changed = list(story_ground.spawn_sites(compiler, ir, 133))
    assert [a.rule["effects"]["parent:133"] for a in changed if a.source == 5] == [87]


def test_request(monkeypatch):
    """A selector may stay at boot value until the next delivery."""
    args = Namespace(solver=None, story=None, seed=1)
    cycle = {
        "counter": "n",
        "fluid": "item",
        "vessel": "parent:7",
        "actual": "type",
        "request": "order",
        "player": 9,
        "before": {"n": 2, "item": 0, "parent:7": 9, "type": 0, "order": 1},
        "choices": {1: ["a"], 2: ["b"]},
        "prepare": [],
        "collect": [],
        "deliver": ["send"],
    }
    make = location_plan.Arc(1, 1, {"production": cycle})
    send = location_plan.Arc(2, 2, {"delivery": cycle})
    effects = {
        "a": {"item": 7, "type": 1},
        "send": {"item": 0, "n": 1, "order": 2},
        "b": {"item": 7, "type": 2},
    }
    monkeypatch.setattr(story_cycle.panel, "replay_trace", lambda *args: args[-1])
    monkeypatch.setattr(
        story_cycle.model,
        "deltas",
        lambda cmd: [(k, None, v) for k, v in effects[cmd].items()],
    )
    commands = []
    with pytest.raises(ValueError, match="unmatched"):
        story_cycle.execute(args, commands, send)
    for arc in (make, send, make):
        story_cycle.execute(args, commands, arc)
    assert commands == ["a", "send", "b"]
    with pytest.raises(ValueError, match="unconfirmed"):
        story_cycle.execute(args, commands, send)


def test_room_domains():
    """A one-way crossing clears a tool, and another approach restores it."""
    guard = {"guards": [("tool", [1], True)]}
    arcs = [
        location_plan.Arc(0, 1, {"effects": {"tool": 1}}),
        location_plan.Arc(1, 2, {"effects": {"tool": 0}}),
        location_plan.Arc(2, 3, guard),
        location_plan.Arc(1, 4, {}),
        location_plan.Arc(4, 5, guard),
    ]
    for active in ({0, 1, 3, 4}, set(range(6))):
        table = location_plan.Table(arcs, {"tool": 0})
        values, enabled = story_win.reachable(table)
        assert story_win.story_cost.localize(table, enabled, values) == active
        arcs.append(location_plan.Arc(5, 2, {}))


def test_labels():
    """Admission requires both the value inclusion and a no-costlier suffix."""
    labels = location_plan.Labels()
    tool = ("tool", frozenset({1, 2}))
    key = ("key", frozenset({1}))
    assert labels.settle([tool], 4)
    assert not labels.settle([key, ("tool", frozenset({2}))], 5)
    assert labels.settle([key, tool], 3)
    assert labels.settle([("tool", frozenset({3}))], 7)


def test_access_chain():
    """Recover the last required acquisition and avoid a redundant earlier pickup."""
    player = 7
    first = ("parent:3", [player], True)
    second = ("parent:4", [player], True)
    arcs = [
        location_plan.Arc(0, 1, {}, cost=0),
        location_plan.Arc(1, 1, {"effects": {"parent:3": player}}, cost=3),
        location_plan.Arc(1, 2, {"guards": [first], "effects": {"parent:3": 1}}),
        location_plan.Arc(2, 2, {"effects": {"parent:4": player}}),
        location_plan.Arc(2, 3, {"guards": [second]}),
    ]
    table = location_plan.Table(arcs, {"parent:3": 1, "parent:4": 2})
    values, enabled = story_win.reachable(table)
    assert story_win.story_cost.custody(table, enabled, values, player, 3) == [second]
    support = story_win.story_cost.Support(table, enabled, values)
    assert support(3, [("parent:4", frozenset({player}))]) == 6
    resumed = support.resume(table, {"parent:3": 1, "parent:4": player}, 2)
    assert resumed.solve(2, 3, [], 2)["path"] == [4]
    assert resumed.solve(2, 1, [], 2)["status"] == "exhausted"


def test_staging(monkeypatch):
    """The actor must leave the vehicle and revisit the cache after a clock tick."""
    supplies = story_win.story_supplies
    actor = "parent:2"
    compiler = Namespace(
        actor=actor, initial={actor: 9, "global:0": 1, "parent:8": 1, "clock": 0}
    )
    monkeypatch.setattr(
        supplies.model, "deltas", lambda turn: [(k, None, v) for k, v in turn.items()]
    )
    turns = [
        {},
        {actor: 1},
        {actor: 3, "global:0": 3},
        {actor: 4, "global:0": 4},
        {actor: 3, "global:0": 3},
    ]
    assert supplies.staging(compiler, turns, 8, "clock") is None
    turns[3]["clock"] = 1
    assert supplies.staging(compiler, turns, 8, "clock") == (2, 1, 2, 4, 3)

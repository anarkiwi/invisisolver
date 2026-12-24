"""Check survival dependencies from the story alone."""

from types import SimpleNamespace
from tools import (
    blind_survival as survival,
    location_ir,
    recursive_hazards,
    room_history,
)


def test_operations():
    """Verify role bindings against object containment and the source writer."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story = args.target / "planetfall.z3"
    c, arcs, _, ir = location_ir.compile_story(args)
    plans = survival.recover(c, arcs, {"hazards": recursive_hazards.recover(c, ir)})
    beds = plans["sleep"]
    assert sorted(p["room"] for p in beds) == [1, 37, 183, 235]
    assert {p["bed"] for p in beds} == {139}
    assert all(p["reset"] == ["global:22", [0], True] for p in beds)
    w = plans.get("water")
    assert w
    assert w["room"] in c.homes(w["container"])
    assert w["card"] == 192
    assert w["reset"] == ["global:119", [0], True]
    opened, place, fill, take, closed = w["load"]
    assert take == w["take"] and opened == w["drink"][0] and opened != closed
    assert any(
        a.source == w["source"]
        and a.commands
        and a.commands[0] == fill
        and a.rule["effects"].get(f"parent:{w['liquid']}") == w["container"]
        for a in arcs
    )
    assert any(
        a.source == w["source"]
        and a.commands
        and a.commands[0] == place
        and a.rule["effects"].get(f"parent:{w['container']}")
        for a in arcs
    )


def test_observed_reset(monkeypatch):
    """Reject failed boarding and incomplete recovery and wait for an actual reset."""
    args = SimpleNamespace(horizon=4)
    c = SimpleNamespace(actor="parent:10", player=10)
    plan = {
        "room": 9,
        "bed": 8,
        "board": "in",
        "wait": "tick",
        "leave": "out",
        "recover": "take",
        "guards": [["level", [0], False]],
        "reset": ["level", [0], True],
    }
    initial = {c.actor: 9, "parent:12": 10, "level": 1}
    final = initial.copy()
    turns = [[], [(c.actor, 9, 8)], [], [("level", 1, 0)], []]
    monkeypatch.setattr(
        survival.joint_replay,
        "prompt",
        lambda a, b, p: (final if p else initial).copy(),
    )
    monkeypatch.setattr(room_history, "replay", lambda a, p: turns)
    monkeypatch.setattr(survival.model, "deltas", lambda t: t)
    assert survival.rest(args, c, plan, []) == ["in", "tick", "tick", "out", "take"]
    final["parent:12"] = 9
    assert survival.rest(args, c, plan, []) is None
    turns[1] = []
    assert survival.rest(args, c, plan, []) is None
    initial["level"] = 0
    assert survival.rest(args, c, plan, []) is None

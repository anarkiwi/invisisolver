"""Exercise goal-driven planning without selecting a release strategy."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

from tools import plan_study, story_win
from tools.location_plan import Arc, Table


def test_independent(tmp_path):
    """A renamed image and an ordinary room description suffice for a short plan."""
    story = tmp_path / "input.z3"
    shutil.copyfile("target/zork1.z3", story)
    code = """
import sys
from tools import story_win
story_win.main()
assert not any(name.startswith("tools.blind_") for name in sys.modules)
assert not {"tools.specialized_win","tools.suspended","tools.plan_study"} & sys.modules.keys()
"""
    result = json.loads(
        subprocess.check_output(
            [
                sys.executable,
                "-c",
                code,
                str(story),
                "--ending",
                "You are behind the white house.",
            ]
        )
    )
    assert result["solved"] and result["status"] == "verified"
    assert result["goal"]["room"] == 85
    assert result["commands"] and result["dependencies"]
    assert list(tmp_path.iterdir()) == [story]


@pytest.mark.parametrize("game", ["planetfall", "zork1", "zork3", "suspended"])
def test_attempt(game, tmp_path):
    """Each release must expose its own inferred requirements and verified progress."""
    marker, score = plan_study.ENDINGS[game]
    story = tmp_path / "anonymous.z3"
    shutil.copyfile(Path("target") / (game + ".z3"), story)
    args = argparse.Namespace(
        story=story,
        solver=Path("target/release/invisisolver"),
        vm=Path("/usr/games/dfrotz"),
        seed=1,
        limit=10000,
        wait_limit=16,
        ending=marker,
        require=[score],
    )
    result = story_win.solve(args)
    goal = result["goal"]
    assert result["solved"], result["status"]
    assert story_win.replay(args, result["commands"])
    if game == "suspended":
        assert goal["status"] == "indexed output" and len(result["actors"]) > 1
        (caller,) = goal["callers"]
        assert {k: v for k, [v], p in caller["guards"] if p} == {
            "parent:10": 13,
            "global:174": 11,
            "global:175": 59,
        }
    elif game == "zork1":
        assert len(goal["budget"]["items"]) == 19
        assert not result["unreachable"]
        assert not result["failed"]
        assert set(k for k, _, _ in result["achieved"]) == set(
            k for k, _, _ in story_win.requirements(goal)
        )
    elif game == "zork3":
        assert len(goal["gates"][0]["equipment"]) == 7
        assert {key for key, _, _ in result["achieved"]} >= {
            "parent:13",
            "parent:90",
            "parent:59",
            "parent:77",
            "parent:111",
            "parent:148",
            "parent:213",
        }
    else:
        assert len(goal["guards"]) == 3


def test_score_gate():
    """A deposit and a visit are jointly necessary to cross a score exit."""
    arcs = [
        Arc(0, 1, {}, cost=0),
        Arc(1, 2, {}, ("n",)),
        Arc(2, 1, {}, ("s",)),
        Arc(1, 1, {"effects": {"parent:7": 8}}, ("store",)),
        Arc(1, 3, {"exit": "gate", "guards": [("flag", [0], False)]}, ("enter",)),
    ]
    initial = {"parent:7": 0, "flag": 0}
    story_win.score_exits(
        arcs, initial, {"visits": [2], "items": [7], "holder": 8, "flag": "flag"}
    )
    plan = Table(arcs, initial).solve(0, 3, [], 100)
    assert set(plan["path"]) == set(range(5))
    for skip in (1, 3):
        assert "path" not in Table(arcs[:skip] + arcs[skip + 1 :], initial).solve(
            0, 3, [], 100
        )


def test_verification(monkeypatch):
    """A goal command and every extra marker must survive independent replay."""
    args = argparse.Namespace(
        vm="vm", story="sample", seed=1, ending="target", require=["success"], limit=20
    )
    table = Table([Arc(0, 1, {}, cost=0)], {})
    goal = {"room": 1, "guards": [], "commands": ["a", "b"]}

    def replay(_argv, **kwargs):
        return argparse.Namespace(
            stdout="target success" if kwargs["input"] == "b\n" else "target"
        )

    monkeypatch.setattr(subprocess, "run", replay)
    assert story_win.witness(args, table, goal)["commands"] == ["b"]
    args.require.append("absent")
    assert story_win.witness(args, table, goal)["status"] == "unverified output"
    goal["room"] = 2
    assert story_win.witness(args, table, goal)["status"] == "exhausted"
    with pytest.raises(SystemExit):
        story_win.main(["sample", "--ending", " "])


def test_prefix_history(monkeypatch):
    """Visiting a room does not require remaining in it at the final prompt."""
    args = argparse.Namespace(story=None, solver=None, seed=1)
    initial = {"global:0": 1, "@visited:3": 0}
    turns = [
        {"globals": [{"global": 0, "before": 1, "after": 3}], "objects": []},
        {"globals": [{"global": 0, "before": 3, "after": 1}], "objects": []},
    ]
    monkeypatch.setattr(story_win.panel, "replay_trace", lambda *_: turns)
    tests = [("@visited:3", [1], True)]
    assert story_win.verify_prefix(args, initial, [], tests) == "verified"
    assert (
        story_win.verify_prefix(args, initial, [], tests + [("global:0", [3], True)])
        == "final guard mismatch"
    )
    assert initial["@visited:3"] == 0


@pytest.mark.parametrize(
    "reset, room_only", [(False, False), (True, False), (False, True)]
)
def test_compose_observed_guards(monkeypatch, reset, room_only):
    """Release requires arming and opens a hidden latch but may disarm the lock."""
    args = argparse.Namespace(story=None, solver=None, seed=1, limit=100, wait_limit=0)
    armed = ("global:1", [1], True)
    released = ("global:2", [1], True)
    latch = ("global:3", [1], True)
    initial = {"global:0": 1, "global:1": 0, "global:2": 0, "global:3": 0}
    arcs = [
        Arc(0, 1, {}, cost=0),
        Arc(1, 1, {"effects": {"global:1": 1}}, ("arm",)),
        Arc(1, 1, {"effects": {"global:2": 1}}, ("release",)),
        Arc(1, 2, {"guards": [released, armed, latch]}, ("cross",)),
    ]
    goal = {
        "room": 2,
        "guards": [] if room_only else [released, armed, latch],
        "commands": ["enter"],
    }
    compiler = argparse.Namespace(
        initial=initial, rooms=(), boundaries=None, loads=None
    )

    def trace(_solver, _story, _seed, commands):
        state = [1, 0, 0, 0]
        for command in commands:
            before = state.copy()
            if command == "arm":
                state[1] = 1
            elif command == "release":
                state[2] = 1
                state[3] = state[1]
                if reset:
                    state[1] = 0
            yield {
                "objects": [],
                "globals": [
                    {"global": i, "before": old, "after": state[i]}
                    for i, old in enumerate(before)
                    if old != state[i]
                ],
            }

    monkeypatch.setattr(story_win.panel, "replay_trace", trace)
    attempts = []

    def replay(_, commands):
        attempts.append(commands)
        return commands == ["arm", "release", "cross", "enter"] and not reset

    monkeypatch.setattr(story_win, "replay", replay)
    result = story_win.search(args, compiler, arcs, goal)
    if reset:
        assert not result.get("solved") and not attempts
    else:
        assert result["solved"] and result["commands"] == attempts[-1]
        assert not result["unreachable"]


def test_event_crossing(monkeypatch):
    """Only reachable approaches to callback-blocked exits need a probe."""
    index = argparse.Namespace(
        writers={"global:1": [(3, {})]}, sites={3: (4, 0, 0)}, roots={4: ["callback:1"]}
    )
    compiler = argparse.Namespace(
        initial={"global:0": 1, "global:1": 0},
        rooms=(),
        boundaries=None,
        loads=None,
        index=index,
        actor="global:0",
    )
    guard = ("global:1", [1], True)
    arcs = [
        Arc(0, 1, {}, cost=0),
        Arc(1, 2, {"guards": [guard]}, ("east",)),
        Arc(3, 2, {"guards": [guard]}, ("west",)),
    ]
    goal = {"room": 2, "guards": [], "commands": []}
    args = argparse.Namespace(wait_limit=1, limit=20)

    def events(_args, _table, room, actor):
        assert room == 1 and actor == "global:0"
        yield Arc(room, room, {"effects": {"global:1": 1}}, ("wait",))

    monkeypatch.setattr(story_win.location_events, "events", events)
    monkeypatch.setattr(story_win, "replay", lambda _, cmds: cmds == ["wait", "east"])
    result = story_win.search(args, compiler, arcs, goal)
    assert result["solved"] and result["reachable_rooms"] == 2


def test_branch_budget(monkeypatch):
    """A rejected prompt consumes one query and cannot certify progress."""
    args = argparse.Namespace(story=None, solver=None, seed=1, limit=1)
    initial = {"global:0": 1, "global:1": 0, "global:2": 0}
    table = Table([], initial)
    calls = []

    def reject(*_):
        raise ValueError("invalid prompt")

    def query(_room, _target, tests, _limit):
        calls.extend(tests)
        return {"path": [], "bindings": {}}

    monkeypatch.setattr(table, "solve", query)
    monkeypatch.setattr(story_win.panel, "replay_trace", reject)
    monkeypatch.setattr(story_win.story_effects, "execute_plan", lambda *_: ["advance"])
    tests = [("global:1", [1], True), ("global:2", [1], True)]
    assert not story_win.compose(args, table, {}, tests)
    assert calls == tests[:1]
    assert (
        story_win.verify_prefix(args, initial, ["advance"], tests)
        == "invalid prompt history"
    )


@pytest.mark.parametrize("accepted", [True, False])
def test_verified_transfer_suffix(monkeypatch, accepted):
    """Only a finished transfer can provide a prefix for the final crossing."""
    args = argparse.Namespace(story=None, solver=None, seed=1, limit=20)
    empty = ("global:1", [0], True)
    initial = {"global:0": 1, "global:1": 1}
    table = Table(
        [
            Arc(0, 1, {}, cost=0),
            Arc(1, 1, {"effects": {"global:1": 0}}, ("deliver",)),
            Arc(1, 2, {"guards": [empty]}, ("east",)),
        ],
        initial,
    )
    values, enabled = story_win.reachable(table)
    table.estimate = story_win.story_cost.Support(table, enabled, values)
    goal = {"room": 2, "guards": [empty], "commands": [], "cycles": [{"test": empty}]}

    def transfers(*_):
        yield "production", 1, ["load"], initial
        yield "delivery", 0, ["load", "deliver"], initial | {"global:1": 0}

    monkeypatch.setattr(story_win.story_effects, "transfers", transfers)
    monkeypatch.setattr(
        story_win.panel,
        "replay_trace",
        lambda *_: [
            {"objects": [], "globals": [{"global": 1, "before": 1, "after": 0}]}
        ],
    )
    monkeypatch.setattr(
        story_win,
        "replay",
        lambda _, cmds: accepted and cmds == ["load", "deliver", "east"],
    )
    result = story_win.checkpoints(args, table, goal, [empty])
    assert [step["remaining"] for step in result["checkpoints"]] == [1, 0]
    if accepted:
        assert result["solved"] and result["commands"][-1] == "east"
    else:
        assert not result.get("solved")
        assert result["prefix"] == ["load", "deliver"] and result["achieved"] == [empty]

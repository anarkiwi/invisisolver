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
def test_attempt(game):
    """Each release must expose its own inferred requirements and verified progress."""
    marker, score = plan_study.ENDINGS[game]
    args = argparse.Namespace(
        story=Path("target") / (game + ".z3"),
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
    if result["solved"]:
        assert story_win.replay(args, result["commands"])
    elif game == "suspended":
        assert goal["status"] == "indexed output" and len(result["actors"]) > 1
        (caller,) = goal["callers"]
        assert {k: v for k, [v], p in caller["guards"] if p} == {
            "parent:10": 13,
            "global:174": 11,
            "global:175": 59,
        }
    elif game == "zork1":
        assert len(goal["budget"]["items"]) == 19
        assert ("parent:105", [197], True) in result["achieved"]
        assert ("@visited:27", [1], True) in result["achieved"]
        assert result["prefix"]
        assert not {key for key, _, _ in result["unreachable"]} & {
            "parent:229",
            "parent:140",
            "parent:133",
        }
    elif game == "zork3":
        assert len(goal["gates"][0]["equipment"]) == 7
        assert {key for key, _, _ in result["achieved"]} >= {"parent:13", "parent:90"}
    else:
        assert not result["unreachable"]
        assert result["status"] != "room unreachable in relaxed model"
        assert result["checkpoints"][0]["phase"] == "production"
        assert result["transfer_prefix"]
        assert [
            s["remaining"] for s in result["checkpoints"] if s["phase"] == "delivery"
        ] == [1, 0]
        assert goal["cycles"][0]["test"] in result["achieved"]
        assert len(goal["cycles"]) == 1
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

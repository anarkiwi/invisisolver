"""Check goal-only scoring, boot rejection and independence from solution files."""

import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from tools import puzzle_study


def test_ledger(tmp_path, monkeypatch, capsys):
    """Replay the real lamp predicate from a directory with no guide."""
    game = "zork3"
    story = Path("target/zork3.z3")
    solver = Path("target/release/invisisolver")
    (tmp_path / story.name).write_bytes(story.read_bytes())
    monkeypatch.setattr(puzzle_study.plan_study, "ENDINGS", {game: ("won",)})
    args = [
        str(tmp_path / "study"),
        "--target",
        str(tmp_path),
        "--seeds",
        "1",
        "--vm",
        str(solver),
        "--match-work",
        "--probes",
        "100",
    ]
    puzzle_study.main(args)
    result = json.loads(capsys.readouterr().out)
    assert (
        result["milestones"]["zork3-1"]["probes"] <= result["flat"]["zork3-1"]["probes"]
    )
    for arm in ("flat", "milestones"):
        row = result[arm]["zork3-1"]
        assert row["first"]["lamp"] == 1 and not row["solved"]
        assert row["coverage"] >= row["coherent"] >= 1
        assert "ring" in row["missing"]
    puzzle_study.main(args)
    assert result == json.loads(capsys.readouterr().out)
    with pytest.raises(ValueError, match="changed scoring"):
        puzzle_study.main([*args, "--depth", "2"])
    args[0] = str(tmp_path / "subsets")
    puzzle_study.main([*args, "--subsets"])
    paired = json.loads(capsys.readouterr().out)
    assert paired["baseline"] == "milestones"
    assert paired["subsets"]["zork3-1"]["first"]["lamp"] == 1
    with pytest.raises(SystemExit):
        puzzle_study.main([*args, "--seeds", "1", "1"])


def test_joint(tmp_path, monkeypatch):
    """Facts satisfied at separate prompts cannot complete a conjunction."""
    story = tmp_path / "game"
    story.write_bytes(b"sample")
    state = {"parent:1": 4, "global:4": 0}
    monkeypatch.setattr(
        puzzle_study.world,
        "inventory",
        lambda _: {k: {"initial": v} for k, v in state.items()},
    )
    turns = [
        {"turn": 0, "changes": {}},
        {"turn": 1, "changes": {"parent:1": 3}},
        {"turn": 2, "changes": {"parent:1": 4, "global:4": 1}},
    ]
    monkeypatch.setattr(puzzle_study.panel, "replay_trace", lambda *_: turns)
    monkeypatch.setattr(
        puzzle_study.model,
        "deltas",
        lambda t: [(k, None, v) for k, v in t["changes"].items()],
    )
    goals = {
        "first": [{"parent": [1, 3]}],
        "joint": [{"parent": [1, 3]}, {"global": [4, 1]}],
    }
    assert puzzle_study.checkpoints(None, story, 1, [], goals) == {"first": 1}
    row = {
        "commands": ["a", "b"],
        "achieved": ["joint"],
        "witnesses": [],
        "reached": ["joint"],
    }
    with pytest.raises(ValueError, match="inconsistent"):
        puzzle_study.verify(SimpleNamespace(solver=None, depth=2), story, 1, row, goals)
    with pytest.raises(ValueError, match="already true"):
        puzzle_study.checkpoints(None, story, 1, [], {"boot": [{"parent": [1, 4]}]})


def test_calibration(tmp_path, monkeypatch):
    """The independent reference must win and witness every requested predicate."""
    args = SimpleNamespace(solver="solver", vm="vm", tasks=tmp_path, target=tmp_path)
    game = "zork1"
    goal = {
        "story_sha256": "story",
        "terminal_pc": 42,
        "goals": {"puzzle": [{"global": [4, 1]}]},
    }
    (tmp_path / "zork1.json").write_text(json.dumps(goal), encoding="utf8")

    def invoke(cmd, *_):
        if cmd[0] == "vm":
            return " ".join(puzzle_study.plan_study.ENDINGS[game])
        return json.dumps(
            {"story_sha256": "story", "ending_pc": 42, "commands": ["wait"]}
        )

    monkeypatch.setattr(puzzle_study.plan_study, "invoke", invoke)
    hits = {"puzzle": 1}
    monkeypatch.setattr(puzzle_study, "checkpoints", lambda *_: hits)
    assert puzzle_study.calibrate(args, game, 1) == {"puzzle": 1}
    hits.clear()
    with pytest.raises(ValueError, match="puzzle"):
        puzzle_study.calibrate(args, game, 1)

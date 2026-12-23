"""Exercise full deletion, bounded native failure and independent replay gating."""

import json
from pathlib import Path
import subprocess
from types import SimpleNamespace

import pytest

from tools import operator_study as study
from tools.test_constraints import rule

STORY = Path("target/zork1.z3")
SOLVER = Path("target/release/invisisolver")


def walk():
    """A move to an adjacent room, a goal and one unused probe."""
    data = STORY.read_bytes()
    return {
        "story": list(data[2:4] + data[18:24] + data[28:30]),
        "seed": 1,
        "goal": "North of House",
        "diagnostics": {"ending": ["secret"]},
        "rules": [
            rule(0, "n", 64, destination=137),
            dict(rule(1, "look", 137, [0]), goal=True),
            dict(rule(2, "read", 64), locations=[]),
        ],
    }


def test_projection():
    """Preserve reachability through a deleted join without its identity."""
    model = walk()
    model["rules"].append(rule(3, "secret", 137, [0, 2]))
    model["rules"][1]["requires"] = [0, 3]
    stripped = study.remove(model, 3)
    assert "secret" not in json.dumps(stripped)
    assert stripped["rules"][1]["requires"] == [0, 2]
    assert model["rules"][1]["requires"] == [0, 3]
    assert [r["id"] for r in study.remove(model, 0)["rules"]] == [0, 1, 2]


def test_experiment(tmp_path, monkeypatch, capsys):
    """A missing move is repairable, a lost terminal is not, and a probe is dispensable."""
    source = tmp_path / "model"
    source.write_text(json.dumps(walk()), encoding="utf8")
    evidence = tmp_path / "evidence"
    row = {"solved": 1, "executed": 1}
    evidence.write_text(
        json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8"
    )
    out = tmp_path / "study"
    args = list(map(str, [out, STORY, source, evidence, "--vm", SOLVER]))
    calls = []

    def replay(_vm, _story, _seed, commands, _markers):
        calls.append(commands)
        turns = study.panel.replay_trace(SOLVER, STORY, 1, commands)
        return (
            any(
                e["object"] == 44 and e["field"] == 4 and e["after"] == 137
                for e in study.panel.changes(turns[-1])
            ),
            "",
        )

    monkeypatch.setattr(study.repair_study, "replay", replay)
    study.main(args)
    result = json.loads(capsys.readouterr().out)
    assert result["counts"] == {
        "already_solved/win": 1,
        "inserted/win": 1,
        "no_gap/no schedule": 1,
    }
    study.main(args)
    assert json.loads(capsys.readouterr().out) == result
    assert len(calls) == 3
    evidence.write_text(
        json.dumps({"native": {"after": {"seed-1": {"solved": 0}}}}), encoding="utf8"
    )
    with pytest.raises(ValueError, match="unverified"):
        study.main(args)


def test_failure_modes(tmp_path):
    """A cap cannot be reported as exhaustion or an unrelated evaluator error."""
    args = SimpleNamespace(out=tmp_path, solver=SOLVER, story=STORY)
    model = walk()
    assert study.schedule(args, model, model["goal"], 0) == (
        [],
        0,
        {"stop": "trial limit", "depth": 0},
    )
    model["story"] = []
    with pytest.raises(subprocess.CalledProcessError):
        study.schedule(args, model, model["goal"], 1)


def test_reset_from_candidate(monkeypatch):
    """A physical repair needs the candidate's own prompt and reset code."""
    args = SimpleNamespace(solver=SOLVER, story=STORY, vm="unused")
    monkeypatch.setattr(study, "schedule", lambda *_: (["look"], 1, {}))
    monkeypatch.setattr(
        study.suspended, "lift", lambda *_: ({"1": "Blue", "2": "Red"}, None)
    )
    monkeypatch.setattr(study.suspended, "requirements", lambda _: {"global:129": 73})
    monkeypatch.setattr(
        study.suspended,
        "reset",
        lambda _c, _b, turns, verb: (
            [2, 1] if turns[1]["command"] == "look" and verb == 73 else []
        ),
    )
    monkeypatch.setattr(study.repair_study, "replay", lambda *_: (False, ""))
    row = study.score(args, study.suspended.DIGEST, walk(), ["goal", 1], "removed")
    assert row["commands"] == [
        "look",
        "iris,press red circle",
        "iris,press blue circle",
    ]
    assert row["diagnostics"]["stop"] == "replay_failed"
    assert row["solved"] == 0
    study.complete.cache_clear()
    study.reset_slice.cache_clear()

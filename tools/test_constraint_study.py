"""Check per-seed order preparation and cost-preserving ledger resume."""

import json
import subprocess
from types import SimpleNamespace

import pytest
from stoneburner import Ledger

from tools import ablation, constraint_study, constraints, suspended
from tools.test_constraints import rule


def test_seed_models(tmp_path, monkeypatch):
    """Hold operator inputs fixed while boot state varies across seeds."""
    args = SimpleNamespace(
        story="fixture",
        solver="solver",
        out=tmp_path,
        model=tmp_path / "model",
        pairs=tmp_path / "pairs",
    )
    rules = [
        rule(0, "go", 1, destination=2),
        rule(1, "get", 2, [0]),
        rule(2, "read", 2, [1]),
    ]
    args.model.write_text(json.dumps({"rules": rules, "goal": "done"}), encoding="utf8")
    args.pairs.write_text(
        json.dumps(
            [
                {"from": 0, "to": 1, "won": True, "consistent": False},
                {"from": 1, "to": 2, "won": True, "consistent": True},
            ]
        ),
        encoding="utf8",
    )
    starts = []

    def boot(_solver, _story, seed):
        starts.append(seed)
        return {44: seed}

    monkeypatch.setattr(constraints, "boot", boot)
    monkeypatch.setattr(
        constraint_study, "execute", lambda *_: {"trials": None, "commands": []}
    )
    evaluate = constraint_study.evaluator(args, suspended.DIGEST)
    assert evaluate("reference", 1)["diagnostics"]["ordered_pairs"] == 3
    assert evaluate("drop", 1)["edges"] == 0
    assert evaluate("recover", 1)["restored"] == 2
    assert evaluate("recover", 2)["restored"] == 0
    assert starts == [1, 2]


def test_worker_failure(monkeypatch):
    """A missing story is an evaluator failure even for assisted planning."""
    args = SimpleNamespace(story="missing", solver="solver")

    def failure(cmd, **_):
        return subprocess.CompletedProcess(cmd, 1, stderr="Error: missing story")

    monkeypatch.setattr(subprocess, "run", failure)
    with pytest.raises(subprocess.CalledProcessError) as error:
        constraint_study.execute(args, "rules", 42, "goal", suspended.DIGEST)
    assert "tools.suspended" in error.value.cmd


def test_resume_between_arms(tmp_path, monkeypatch):
    """Resume from the checked control in a completed removal comparison."""
    seen = []

    def evaluate(policy, _seed):
        seen.append(policy)
        return {
            "solved": 1,
            "commands": ["act"],
            "length": 1,
            "executed": 1,
            "learned": 1,
            "edges": int(policy == "reference"),
            "restored": 0,
        }

    args = (tmp_path / "study", {"story": "id", "target": "edges"}, [1], evaluate)
    ask = Ledger.ask

    def interrupt(ledger, study, policies, **options):
        if policies[0]["arm"] == "recover":
            raise InterruptedError
        return ask(ledger, study, policies, **options)

    with monkeypatch.context() as scoped:
        scoped.setattr(Ledger, "ask", interrupt)
        with pytest.raises(InterruptedError):
            ablation.run(*args)
    result = ablation.run(*args)
    assert seen == ["reference", "drop", "recover"]
    assert result["measurements"]["recover"]["seed-1"]["edges"] == [1, 0]


def test_changed_control():
    """Reject a witness that claims less work than its archived comparison."""
    history = ablation.History("story")
    choice = {"arm": "drop", "source": "explore"}
    control = {
        "solved": 1,
        "executed": 4,
        "length": 2,
        "learned": 2,
        "edges": 1,
        "restored": 0,
    }
    pairs = {key: [value, value] for key, value in control.items()}
    witnesses = {
        "/native/proposal": choice,
        "/measurements": {"seed-1": pairs},
        "/native/before": {"seed-1": dict(control, executed=1)},
    }
    with pytest.raises(ValueError, match="paired measurements"):
        history(choice, witnesses)

"""Exercise real V3 searches, ledger decisions and native witness retrieval."""

import json
import subprocess
from contextlib import closing

import pytest
from stoneburner.ledger import Ledger

from tools import study


def test_development(tmp_path, capsys, monkeypatch):
    """Distinguish two route gains by their work on the remaining case."""
    results = []
    for threads in ("1", "3"):
        monkeypatch.setenv("RAYON_NUM_THREADS", threads)
        out = tmp_path / threads
        study.main(
            [str(out), "tests/study.json", "edges", "globals", "all", "--protect-work"]
        )
        results.append(json.loads(capsys.readouterr().out))
    first = results[0]
    assert first == results[1]
    assert first["spent"] == 2
    assert first["nominations"] == first["frontier"]
    assert first["arms"][first["baseline"].replace("/edges", "/all")]["losses"] == [
        ["signal", "work"]
    ]
    assert len(first["frontier"]) == 1
    best = first["frontier"][0]
    assert best.endswith("/globals")
    ledger = Ledger(tmp_path / "1/study.sqlite")
    with closing(ledger.db):
        result = ledger.explain(first["study"], best, coordinate=("switches", "cost"))
        assert result["row"]["delta"] == 1
        evidence = result["witnesses"]
        assert evidence["/native/cases/0/leader/stop"] == "frontier"
        (hit,) = evidence["/native/cases/0/candidate/results"]
        assert hit["commands"][:5] == ["red", "blue", "wait", "wait", "open"]
        assert "VICTORY" in hit["output"]


def test_work_guard(tmp_path, capsys):
    """Separate a tied route from an increase in executed probes."""
    for guard, decision in (([], "retain"), (["--protect-work"], "blocked")):
        out = tmp_path / decision
        study.main([str(out), "tests/study-stories.json", "edges", "globals", *guard])
        summary = json.loads(capsys.readouterr().out)
        (arm,) = summary["arms"].values()
        assert arm["decision"] == decision
        if guard:
            assert arm["losses"] == [["house", "work"]]
            assert not summary["nominations"]


def test_changed_inputs(tmp_path, capsys):
    """Reject a mismatched story, invented success or missing case."""
    out = tmp_path / "run"
    study.main([str(out), "tests/study.json", "globals", "edges"])
    result = json.loads(capsys.readouterr().out)
    (arm,) = result["arms"].values()
    assert arm["losses"] == [["clock", "cost"], ["switches", "cost"]]
    plan = json.loads((out / "plan.json").read_bytes())
    native = json.loads((out / "edges/evidence.json").read_bytes())["native"]
    row = native["cases"][0]
    for side, change in (
        ("leader", {"seed": 0}),
        ("leader", {"verified_length": 2}),
        ("candidate", {"stop": "goal"}),
        ("case", {"goal": "other"}),
    ):
        original = row[side]
        row[side] = {**original, **change}
        with pytest.raises(ValueError):
            study.export(tmp_path / "bad", plan, plan["policies"], native)
        row[side] = original
    native["cases"].pop()
    with pytest.raises(ValueError):
        study.export(tmp_path / "bad", plan, plan["policies"], native)


def test_failure(tmp_path):
    """A failed evaluator consumes a lease and produces no nomination."""
    out = tmp_path / "failed"
    with pytest.raises(subprocess.CalledProcessError):
        study.main(
            [
                str(out),
                "tests/study.json",
                "edges",
                "globals",
                "--solver",
                "/usr/bin/false",
            ]
        )
    comparison = json.loads((out / "globals/comparison.json").read_bytes())
    ledger = Ledger(out / "study.sqlite")
    with closing(ledger.db):
        summary = ledger.show(comparison["study"])
        assert summary["arms"][comparison["candidate"]]["decision"] == "invalid"
        assert summary["spent"] == 1
        assert not summary["nominations"]

"""Exercise real searches, ledger decisions and native witness retrieval."""

import json
import subprocess
from pathlib import Path

import pytest
from stoneburner import Ledger

from tools import study


def test_development(tmp_path, capsys, monkeypatch):
    """Both keys that keep the globals recover every goal the object key loses."""
    results = []
    for threads in ("1", "3"):
        monkeypatch.setenv("RAYON_NUM_THREADS", threads)
        out = tmp_path / threads
        study.main(
            [
                str(out),
                "tests/study.json",
                "world",
                "exact",
                "world-globals",
                "--protect-work",
            ]
        )
        results.append(json.loads(capsys.readouterr().out))
    first = results[0]
    assert first == results[1]
    assert first["spent"] == 2
    solved = [[name, "solved"] for name in ("clock", "signal", "switches")]
    for arm in first["arms"].values():
        assert arm["gains"] == solved and not arm["losses"]
    assert sorted(first["nominations"]) == sorted(first["arms"])
    best = first["baseline"].replace("/world", "/world-globals")
    with Ledger(tmp_path / "1/study.sqlite") as ledger:
        result = ledger.explain(first["study"], best, coordinate=("switches", "solved"))
        assert result["row"]["delta"] == 1
        length = ledger.explain(first["study"], best, coordinate=("switches", "length"))
        assert length["row"]["verdict"] == "neutral"
        assert "delta" not in length["row"]
        evidence = result["witnesses"]
        assert evidence["/native/cases/0/leader/stop"] == "frontier"
        (hit,) = evidence["/native/cases/0/candidate/results"]
        assert hit["commands"][:5] == ["red", "blue", "wait", "wait", "open"]
        assert "VICTORY" in hit["output"]


def test_work_guard(tmp_path, capsys):
    """Separate a tied route from an increase in executed probes."""
    for guard, decision in (([], "retain"), (["--protect-work"], "blocked")):
        out = tmp_path / decision
        study.main([str(out), "tests/study-stories.json", "world", "exact", *guard])
        summary = json.loads(capsys.readouterr().out)
        (arm,) = summary["arms"].values()
        assert arm["decision"] == decision
        if guard:
            assert ["house", "executed"] in arm["losses"]
            assert all(key == "executed" for _, key in arm["losses"])
            assert not summary["nominations"]


def test_changed_inputs(tmp_path, capsys):
    """Reject a mismatched story, invented success or missing case."""
    out = tmp_path / "run"
    study.main([str(out), "tests/study.json", "world-globals", "world"])
    result = json.loads(capsys.readouterr().out)
    (arm,) = result["arms"].values()
    assert arm["losses"] == [
        [name, "solved"] for name in ("clock", "signal", "switches")
    ]
    plan = json.loads((out / "plan.json").read_bytes())
    native = json.loads((out / "world/evidence.json").read_bytes())["native"]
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
                "exact",
                "world",
                "--solver",
                "/usr/bin/false",
            ]
        )
    comparison = json.loads((out / "world/comparison.json").read_bytes())
    with Ledger(out / "study.sqlite") as ledger:
        summary = ledger.show(comparison["study"])
        assert summary["arms"][comparison["candidate"]]["decision"] == "invalid"
        assert summary["spent"] == 1
        assert not summary["nominations"]


def test_both_miss(tmp_path, capsys):
    """Exhausting the frontier earlier cannot earn a gain on an unsolved case."""
    source = json.loads(Path("tests/study.json").read_bytes())
    case = next(row for row in source if row["name"] == "clock")
    suite = tmp_path / "short.json"
    suite.write_text(json.dumps([{**case, "budget": 7}]), encoding="utf-8")
    out = tmp_path / "short"
    study.main([str(out), str(suite), "exact", "world", "--protect-work"])
    summary = json.loads(capsys.readouterr().out)
    (arm,) = summary["arms"].values()
    assert arm["decision"] == "retain"
    evidence = json.loads((out / "world/evidence.json").read_bytes())
    assert evidence["measurements"]["clock"]["executed"] == [7, 1]
    assert evidence["measurements"]["clock"]["length"] == [None, None]
    comparison = json.loads((out / "world/comparison.json").read_bytes())
    assert {r["key"] for r in comparison["coordinates"] if "delta" in r} == {"solved"}


def test_resume(tmp_path, capsys):
    """The ledger schedules the pool and preserves completed arms across runs."""
    args = [
        str(tmp_path / "dev"),
        "tests/study.json",
        "world",
        "exact",
        "world-globals",
    ]
    study.main([*args, "--limit", "1"])
    partial = json.loads(capsys.readouterr().out)
    assert partial["spent"] == 1
    (arm,) = partial["arms"]
    assert arm.endswith("/exact")
    with pytest.raises(ValueError):
        study.main([*args, "--resume", "--protect-work"])
    study.main([*args, "--resume"])
    complete = json.loads(capsys.readouterr().out)
    assert complete["study"] == partial["study"]
    assert complete["spent"] == 2
    assert complete["arms"][arm] == partial["arms"][arm]
    assert any(key.endswith("/world-globals") for key in complete["arms"])


def test_confirm(tmp_path, capsys):
    """Require the nominated gain to recur on a disjoint story."""
    cases = json.loads(Path("tests/study.json").read_bytes())
    for case in cases:
        (tmp_path / case["name"]).write_text(json.dumps([case]), encoding="utf-8")
    dev = str(tmp_path / "dev")
    switches = str(tmp_path / "switches")
    study.main([dev, switches, "world", "world-globals"])
    (nominee,) = json.loads(capsys.readouterr().out)["nominations"]
    confirm = ["world", "world-globals", "--confirm-from", dev, "--primary", "solved"]
    with pytest.raises(ValueError, match="confirmation units already used"):
        study.main([str(tmp_path / "overlap"), switches, *confirm])
    study.main([str(tmp_path / "sealed"), str(tmp_path / "clock"), *confirm])
    result = json.loads(capsys.readouterr().out)
    assert result["arm"] == nominee
    assert result["outcome"] == "recommend"
    with Ledger(tmp_path / "dev/study.sqlite") as ledger:
        assert ledger.current()[1].endswith("/world")
        with pytest.raises(ValueError, match="no unused confirmation lock"):
            ledger.confirm(tmp_path / "sealed/world-globals")


@pytest.mark.parametrize(
    "options", [["--limit", "0"], ["--primary", "solved"], ["--confirm-from", "dev"]]
)
def test_invalid_dispatch(options, tmp_path):
    """Dispatch mistakes must fail before writing a ledger."""
    out = tmp_path / "run"
    with pytest.raises(SystemExit):
        study.main([str(out), "tests/study.json", "exact", "world", *options])
    assert not out.exists()


@pytest.mark.parametrize("policies", [["exact"], ["exact", "edges"]])
def test_invalid_policies(policies, tmp_path):
    """A study needs a baseline and a challenger that the solver knows."""
    out = tmp_path / "run"
    with pytest.raises(SystemExit):
        study.main([str(out), "tests/study.json", *policies])
    assert not out.exists()


@pytest.mark.parametrize("suite", ["tests/study.json", "tests/study-stories.json"])
def test_game_search(tmp_path, capsys, suite):
    """Check the actual solver projection against exact search through Stoneburner."""
    out = tmp_path / "game"
    study.main(
        [
            str(out),
            suite,
            "exact",
            "world-globals",
            "--protect-work",
            "--baseline-solver",
            "target/release/invisisolver",
        ]
    )
    summary = json.loads(capsys.readouterr().out)
    (decision,) = summary["arms"].values()
    assert decision["decision"] in {"nominate", "retain"}, decision
    evidence = json.loads((out / "world-globals/evidence.json").read_bytes())
    assert all(m["solved"] == [1, 1] for m in evidence["measurements"].values())
    if "switches" in evidence["measurements"]:
        assert ["switches", "executed"] in decision["gains"]


def test_identical_build_and_policy(tmp_path):
    """Changing paths alone cannot create a challenger."""
    solver = Path("target/release/invisisolver")
    alias = tmp_path / "reference"
    alias.symlink_to(solver.resolve())
    with pytest.raises(ValueError, match="distinct build"):
        study.main(
            [
                str(tmp_path / "run"),
                "tests/study.json",
                "exact",
                "exact",
                "--baseline-solver",
                str(alias),
            ]
        )


def test_directed_repair(tmp_path, capsys):
    """A resumed lease targets verified parent losses and keeps normal promotion gates."""
    out = tmp_path / "repair"
    args = [
        str(out),
        "tests/study.json",
        "exact",
        "world",
        "world-globals",
        "--protect-work",
        "--repair",
        "world",
        "world-globals",
    ]
    study.main([*args, "--limit", "1"])
    first = json.loads(capsys.readouterr().out)
    (parent,) = first["arms"]
    assert first["arms"][parent]["decision"] == "blocked"
    with pytest.raises(ValueError, match="changed frozen"):
        study.main([*args[:-3], "--resume"])
    study.main([*args, "--resume"])
    final = json.loads(capsys.readouterr().out)
    (child,) = final["nominations"]
    report = final["repairs"][child]
    assert report["parent"] == parent
    assert report["progress"] and not report["unresolved"]
    assert report["restored"] == ["clock", "signal", "switches"]
    with Ledger(out / "study.sqlite") as ledger:
        lease = ledger.history(final["study"])[1]["proposal"]
        assert lease["source"] == "repair"
        assert lease["targets"] == report["restored"]
    study.main([*args, "--resume"])
    assert json.loads(capsys.readouterr().out) == final


def test_unnecessary_repair(tmp_path, capsys):
    """A work loss alone cannot justify a solve repair."""
    args = [
        str(tmp_path / "repair"),
        "tests/study-stories.json",
        "world",
        "exact",
        "world-globals",
        "--protect-work",
        "--repair",
    ]
    with pytest.raises(SystemExit):
        study.main([*args, "world-globals", "exact"])
    study.main([*args, "exact", "world-globals"])
    summary = json.loads(capsys.readouterr().out)
    (parent,) = summary["arms"].values()
    assert ["house", "executed"] in parent["losses"]
    assert all(key == "executed" for _, key in parent["losses"])
    assert summary["spent"] == 1


def test_retry(tmp_path, monkeypatch, capsys):
    """A retry preserves its failed bundle and exhausts the dispatch allowance."""
    out = tmp_path / "retry"
    args = [str(out), "tests/study.json", "world", "exact", "world-globals"]

    def unavailable(*_args):
        raise OSError("worker unavailable")

    with monkeypatch.context() as patch:
        patch.setattr(study, "measure", unavailable)
        with pytest.raises(OSError, match="worker unavailable"):
            study.main(args)
    study.main([*args, "--resume"])
    final = json.loads(capsys.readouterr().out)
    assert final["spent"] == 2
    (arm,) = final["arms"]
    assert arm.endswith("/exact")
    assert final["arms"][arm]["decision"] != "invalid"
    assert (
        json.loads((out / "exact/comparison.json").read_bytes())["status"] == "invalid"
    )
    (retry,) = out.glob("exact-*/comparison.json")
    assert json.loads(retry.read_bytes())["status"] == "complete"

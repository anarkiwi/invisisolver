"""Exercise real V3 searches, ledger decisions and native witness retrieval."""

import json
import subprocess
from pathlib import Path

import pytest
from stoneburner import Ledger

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
    assert first["nominations"] == first["verdict_frontier"]
    assert not first["frontier"]
    assert first["arms"][first["baseline"].replace("/edges", "/all")]["losses"] == [
        ["signal", "executed"]
    ]
    assert len(first["nominations"]) == 1
    best = first["nominations"][0]
    assert best.endswith("/globals")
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
        study.main([str(out), "tests/study-stories.json", "edges", "globals", *guard])
        summary = json.loads(capsys.readouterr().out)
        (arm,) = summary["arms"].values()
        assert arm["decision"] == decision
        if guard:
            assert arm["losses"] == [["house", "executed"]]
            assert not summary["nominations"]


def test_changed_inputs(tmp_path, capsys):
    """Reject a mismatched story, invented success or missing case."""
    out = tmp_path / "run"
    study.main([str(out), "tests/study.json", "globals", "edges"])
    result = json.loads(capsys.readouterr().out)
    (arm,) = result["arms"].values()
    assert arm["losses"] == [["clock", "solved"], ["switches", "solved"]]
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
    study.main([str(out), str(suite), "globals", "edges", "--protect-work"])
    summary = json.loads(capsys.readouterr().out)
    (arm,) = summary["arms"].values()
    assert arm["decision"] == "retain"
    evidence = json.loads((out / "edges/evidence.json").read_bytes())
    assert evidence["measurements"]["clock"]["executed"] == [7, 2]
    assert evidence["measurements"]["clock"]["length"] == [None, None]
    comparison = json.loads((out / "edges/comparison.json").read_bytes())
    assert {r["key"] for r in comparison["coordinates"] if "delta" in r} == {"solved"}


def test_resume(tmp_path, capsys):
    """The ledger schedules the pool and preserves completed arms across runs."""
    args = [str(tmp_path / "dev"), "tests/study.json", "edges", "globals", "all"]
    study.main([*args, "--limit", "1"])
    partial = json.loads(capsys.readouterr().out)
    assert partial["spent"] == 1
    (arm,) = partial["arms"]
    assert arm.endswith("/all")
    with pytest.raises(ValueError):
        study.main([*args, "--resume", "--protect-work"])
    study.main([*args, "--resume"])
    complete = json.loads(capsys.readouterr().out)
    assert complete["study"] == partial["study"]
    assert complete["spent"] == 2
    assert complete["arms"][arm] == partial["arms"][arm]
    assert any(key.endswith("/globals") for key in complete["arms"])


def test_confirm(tmp_path, capsys):
    """Require the nominated gain to recur on a disjoint story."""
    cases = json.loads(Path("tests/study.json").read_bytes())
    for case in cases:
        (tmp_path / case["name"]).write_text(json.dumps([case]), encoding="utf-8")
    dev = str(tmp_path / "dev")
    switches = str(tmp_path / "switches")
    study.main([dev, switches, "edges", "globals"])
    (nominee,) = json.loads(capsys.readouterr().out)["nominations"]
    confirm = ["edges", "globals", "--confirm-from", dev, "--primary", "solved"]
    with pytest.raises(ValueError, match="confirmation units already used"):
        study.main([str(tmp_path / "overlap"), switches, *confirm])
    study.main([str(tmp_path / "sealed"), str(tmp_path / "clock"), *confirm])
    result = json.loads(capsys.readouterr().out)
    assert result["arm"] == nominee
    assert result["outcome"] == "recommend"
    with Ledger(tmp_path / "dev/study.sqlite") as ledger:
        assert ledger.current()[1].endswith("/edges")
        with pytest.raises(ValueError, match="no unused confirmation lock"):
            ledger.confirm(tmp_path / "sealed/globals")


@pytest.mark.parametrize(
    "options", [["--limit", "0"], ["--primary", "solved"], ["--confirm-from", "dev"]]
)
def test_invalid_dispatch(options, tmp_path):
    """Dispatch mistakes must fail before writing a ledger."""
    out = tmp_path / "run"
    with pytest.raises(SystemExit):
        study.main([str(out), "tests/study.json", "edges", "globals", *options])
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


def test_victory_triage(tmp_path, capsys):
    """Compare the real generated search at two state limits without rewarding misses."""
    out = tmp_path / "victory"
    study.main(
        [
            str(out),
            "tests/study-victory.json",
            "victory-1",
            "victory-32",
            "--protect-work",
        ]
    )
    summary = json.loads(capsys.readouterr().out)
    (arm,) = summary["arms"]
    assert summary["arms"][arm]["decision"] == "retain"
    assert not summary["nominations"]
    with Ledger(out / "study.sqlite") as ledger:
        result = ledger.explain(summary["study"], arm, coordinate=("barrow", "rooms"))
        assert result["row"]["delta"] > 0
        assert (
            result["witnesses"]["/native/cases/0/leader/search"]["triage"]["stop"]
            == "budget"
        )
    evidence = json.loads((out / "victory-32/evidence.json").read_bytes())
    metrics = evidence["measurements"]["barrow"]
    assert metrics["retained"] == [1, 32]
    assert metrics["length"] == [None, None]
    assert metrics["score_gap"][0] == 350
    plan = json.loads((out / "plan.json").read_bytes())
    report = evidence["native"]
    stats = report["cases"][0]["candidate"]["search"]["triage"]
    stats["novelty_pruned"] += 1
    with pytest.raises(ValueError, match="probe counts"):
        study.export(tmp_path / "bad", plan, plan["policies"], report)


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
        "edges",
        "globals",
        "all",
        "--protect-work",
        "--repair",
    ]
    with pytest.raises(SystemExit):
        study.main([*args, "all", "globals"])
    study.main([*args, "globals", "all"])
    summary = json.loads(capsys.readouterr().out)
    (parent,) = summary["arms"].values()
    assert parent["losses"] == [["house", "executed"]]
    assert summary["spent"] == 1


@pytest.fixture(name="planner_suite")
def make_planner_suite(tmp_path):
    """Bound the joint goal below its witness and copy the fixture for drift tests."""
    source = json.loads(Path("tests/study-planning.json").read_bytes())
    cases = [c for c in source if c["fixture"].endswith("/mail.json")]
    fixture = tmp_path / "goals.json"
    fixture.write_bytes(Path(cases[0]["fixture"]).read_bytes())
    for case in cases:
        case["fixture"] = str(fixture)
        if case["kind"] == "joint":
            case["depth"] = 1
    suite = tmp_path / "suite"
    suite.write_text(json.dumps(cases), encoding="utf-8")
    return suite


def test_planner(planner_suite, tmp_path, capsys):
    """Check real replay outcomes, conditional work and the missing composition."""
    out = tmp_path / "study"
    args = [str(out), str(planner_suite), "causal", "subgoals", "--protect-work"]
    study.main(args)
    summary = json.loads(capsys.readouterr().out)
    assert len(summary["planner"]) == 2
    for arm in summary["planner"].values():
        assert arm["macro"] == {"local": 1, "milestone": 1, "joint": 0}
        assert arm["dependency_gaps"] == ["restored"]
    plan = json.loads((out / "plan.json").read_bytes())
    assert plan["protocol"]["rayon_threads"] == 2
    assert {
        c["role"] for c in plan["coordinates"] if c["group"] == "leaflet-local"
    } == {"diagnostic"}
    evidence = json.loads((out / "subgoals/evidence.json").read_bytes())
    metrics = evidence["measurements"]
    assert metrics["leaflet"]["length"] == [2, 2]
    assert metrics["restored"]["length"] == [None, None]
    assert min(metrics["leaflet"]["states"]) > 0
    study.main([*args, "--resume"])
    assert json.loads(capsys.readouterr().out) == summary
    fixture = Path(plan["cases"][0]["fixture"])
    fixture.write_bytes(fixture.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="changed frozen"):
        study.main([*args, "--resume"])
    with pytest.raises(ValueError, match="fixture changed"):
        study.measure(
            Path("target/release/invisisolver"),
            plan["protocol"]["baseline"],
            planner_suite,
            "causal",
            plan,
        )


def test_local_planner(planner_suite, tmp_path, capsys):
    """A prefix-only evaluation cannot nominate a solver."""
    case = next(
        c for c in json.loads(planner_suite.read_bytes()) if c["kind"] == "local"
    )
    planner_suite.write_text(json.dumps([case]), encoding="utf-8")
    study.main([str(tmp_path / "local"), str(planner_suite), "symbolic", "subgoals"])
    result = json.loads(capsys.readouterr().out)
    (arm,) = result["arms"].values()
    assert arm["decision"] == "retain"
    assert not result["nominations"]
    with pytest.raises(ValueError, match="planner suite"):
        study.main([str(tmp_path / "bad"), str(planner_suite), "exact", "world"])


def test_planner_score():
    """The state cap is independent of executed VM transitions."""
    case = {"depth": 2, "seed": 1, "budget": 2, "kind": "joint"}
    arm = {
        "policy": "causal",
        "seed": 1,
        "story_sha256": "digest",
        "stop": "budget",
        "states": 2,
        "executed": 9,
        "verified_length": None,
        "commands": [],
    }
    assert study.planner_score(case, "digest", "causal", arm)["executed"] == 9
    for change in (
        {"seed": 2},
        {"states": 3},
        {"executed": True},
        {"commands": ["n"]},
        {"verified_length": True},
        {"stop": "goal", "verified_length": 1},
    ):
        with pytest.raises(ValueError):
            study.planner_score(case, "digest", "causal", {**arm, **change})


def test_planner_macro():
    """A local hit cannot supply a missing prerequisite for a fresh search."""
    cases = [
        {"name": name, "target": name, "fixture": "one", "kind": "milestone"}
        for name in ("first", "second", "joint")
    ]
    cases.append({**cases[0], "name": "other", "fixture": "two"})
    cases.append({**cases[1], "name": "local", "kind": "local", "setup": ["open"]})
    plan = {
        "cases": cases,
        "requires": {case["name"]: {} for case in cases},
        "stories": {case["name"]: case["fixture"] for case in cases},
    }
    plan["requires"]["joint"] = {"all": ["first"], "any": ["second", "alternative"]}
    outcomes = {
        "first": {"solved": [1, 1]},
        "second": {"solved": [0, 1]},
        "joint": {"solved": [0, 0]},
        "other": {"solved": [1, 1]},
        "local": {"solved": [1, 1]},
    }
    before = study.planner_summary(plan, outcomes, 0)
    assert before["macro"]["milestone"] == pytest.approx(2 / 3)
    assert not before["dependency_gaps"]
    assert study.planner_summary(plan, outcomes, 1)["dependency_gaps"] == ["joint"]


@pytest.fixture(name="assisted")
def mock_assistance(planner_suite, monkeypatch):
    """Model an experiment with a genuine change in solved status."""
    source = json.loads(planner_suite.read_bytes())
    case = next(c for c in source if c["name"] == "leaflet")
    planner_suite.write_text(json.dumps([case]), encoding="utf-8")
    goal = next(c["goal"] for c in source if c["name"] == "access")
    story = study.digest(Path(case["story"]).read_bytes())

    def evaluate(command, *, env):
        _, mode, suite, policy = command
        assert mode == "--evaluate-planner" and env["RAYON_NUM_THREADS"] == "2"
        assert json.loads(suite.read_bytes()) == [case]
        hit = policy == "dependencies"
        guided = policy != "autonomous"
        attempts = (
            [{"goal": goal, "stop": "goal", "states": 1, "executed": 2}]
            if guided
            else []
        )
        stop = "goal" if hit else "depth"
        attempts.append(
            {"goal": case["goal"], "stop": stop, "states": 2, "executed": 4}
        )
        result = {
            "story_sha256": story,
            "seed": 1,
            "policy": policy,
            "stop": stop,
            "commands": ["open mailbox", "get leaflet"] if hit else [],
            "verified_length": 2 if hit else None,
            "progress": [goal] if guided else [],
            "prefix": ["open mailbox"] if guided and not hit else [],
            "attempts": attempts,
            "states": 3 if guided else 2,
            "executed": 6 if guided else 4,
        }
        return study.encode({"cases": [{"case": case, "result": result}]})

    monkeypatch.setattr(subprocess, "check_output", evaluate)
    return planner_suite


def test_assistance(assisted, tmp_path, capsys):
    """Retain progress on misses and prevent promotion even on a new solve."""
    out = tmp_path / "diagnostic"
    args = [str(out), str(assisted), "milestones", "autonomous", "dependencies"]
    study.main([*args, "--protect-work"])
    summary = json.loads(capsys.readouterr().out)
    assert not summary["nominations"]
    assert len(summary["arms"]) == 2
    winner = next(arm for arm in summary["arms"] if arm.endswith("/dependencies"))
    assert summary["arms"][winner]["gains"] == [["leaflet", "solved"]]
    assert summary["arms"][winner]["gates"] == {"unassisted": "untested"}
    assert summary["planner"][summary["baseline"]]["achieved"] == {"leaflet": 1}
    with Ledger(out / "study.sqlite") as ledger:
        evidence = ledger.explain(
            summary["study"], winner, coordinate=("leaflet", "achieved")
        )
        assert evidence["row"]["role"] == "diagnostic"
        assert evidence["witnesses"]["/native/cases/0/leader/prefix"] == [
            "open mailbox"
        ]
        assert (
            evidence["witnesses"]["/native/cases/0/candidate/attempts"][0]["stop"]
            == "goal"
        )
    report = json.loads((out / "dependencies/evidence.json").read_bytes())
    row = report["native"]["cases"][0]
    case, candidate = row["case"], row["candidate"]
    (goal,) = candidate["progress"]
    for change in (
        {"progress": [goal, goal]},
        {"progress": [case["goal"]]},
        {"attempts": [1]},
        {"states": 4},
        {"prefix": ["open mailbox"]},
    ):
        with pytest.raises(ValueError):
            study.assistance_score(
                case, candidate["story_sha256"], "dependencies", {**candidate, **change}
            )


def test_assistance_dispatch(planner_suite, tmp_path):
    """Reject mixed policy families, supplied prefixes and confirmation."""
    args = [str(tmp_path / "run"), str(planner_suite), "autonomous"]
    with pytest.raises(SystemExit):
        study.main([*args, "causal"])
    with pytest.raises(ValueError, match="fresh development"):
        study.main([*args, "milestones"])
    source = json.loads(planner_suite.read_bytes())
    planner_suite.write_text(
        json.dumps([c for c in source if c["kind"] != "local"]), encoding="utf-8"
    )
    with pytest.raises(ValueError, match="fresh development"):
        study.main(
            [
                *args,
                "dependencies",
                "--confirm-from",
                str(tmp_path),
                "--primary",
                "solved",
            ]
        )


def test_ir_coverage(planner_suite, tmp_path):
    """Replay setup plus the verified route, including bounded misses."""
    out = tmp_path / "study"
    study.main([str(out), str(planner_suite), "subgoals", "semantic", "--ir-coverage"])
    evidence = json.loads((out / "semantic/evidence.json").read_bytes())
    stats = evidence["native"]["ir_coverage"]
    assert stats["leaflet-local"]["replay"]["turns"] == 2
    assert stats["restored"]["replay"]["turns"] == 0
    assert stats["leaflet"]["lifted"] > 0
    assert stats["leaflet"]["replay"]["verified"] > 0
    assert stats["leaflet"]["replay"]["mismatches"] == 0


def test_retry(tmp_path, monkeypatch, capsys):
    """A retry preserves its failed bundle and exhausts the dispatch allowance."""
    out = tmp_path / "retry"
    args = [str(out), "tests/study.json", "edges", "globals", "all"]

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
    assert arm.endswith("/all")
    assert final["arms"][arm]["decision"] != "invalid"
    assert json.loads((out / "all/comparison.json").read_bytes())["status"] == "invalid"
    (retry,) = out.glob("all-*/comparison.json")
    assert json.loads(retry.read_bytes())["status"] == "complete"

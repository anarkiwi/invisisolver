"""Check simultaneous requirements, circular support and release transfers."""

import json

import pytest

from tools import passes
from tools.passes import Fact, Rule, report


def test_layers():
    """A cycle needs a seed and both prerequisites must precede the goal."""
    start, a, b, c, end = (Fact(x) for x in "sabcd")
    rules = {
        start: [],
        a: [Rule("loop", frozenset([b])), Rule("start", frozenset([start]))],
        b: [Rule("step", frozenset([a]))],
        c: [
            Rule("unknown", frozenset(), ("unbound",)),
            Rule("independent", frozenset()),
        ],
        end: [Rule("join", frozenset([b, c]))],
    }
    cold = report(rules, set(), end)
    assert cold["predicates"][cold["goal"]]["forward"] is None
    warm = report(rules, {start}, end)
    assert warm["predicates"][warm["goal"]]["forward"] == 3
    assert warm["passes"][-1]["joined"] == 5
    assert warm["passes"][0]["joined"] == 0
    assert warm["passes"][1]["forward"] == 3


def test_mutex():
    """Different visible objects can coexist, contradictory field values cannot."""
    first = Fact("parent:7", (3, 4))
    second = Fact("parent:7", (3, 4), True)
    assert list(passes.conflicts([first, second])) == ["parent:7"]
    assert not list(passes.conflicts([Fact("scope", (3,)), Fact("scope", (4,))]))
    with pytest.raises(ValueError, match="negative"):
        passes.probe(type("Args", (), {"wait_limit": -1}), None, None, None)


@pytest.mark.parametrize(
    "game,pc", [("planetfall", 78302), ("suspended", 54670), ("zork1", 43093)]
)
def test_release(game, pc, capsys):
    """Check release-specific facts after binary-only inference."""
    passes.main([f"target/{game}.z3", str(pc), "--wait-limit", "10"])
    data = json.loads(capsys.readouterr().out)
    rows = data["predicates"]
    goal = rows[data["goal"]]
    assert goal["forward"] is None
    assert data["passes"][-1]["backward"] == len(rows)
    needs = [rows[i] for i in goal["options"][0]["needs"]]
    if game == "planetfall":
        assert {p["field"] for p in needs if p["exclude"]} == {
            "global:55",
            "global:59",
            "global:117",
        }
        assert any(
            p["verified"]
            and p["commands"] == ["wait"] * 8 + ["in"]
            and p["destination"] == 167
            for p in data["probes"]
        )
        assert data["passes"][-1]["joined"] > data["baseline"][-1]["joined"]
        assert any(
            r["field"] == "parent:71" and r["values"] == [176] and r["exclude"]
            for r in rows
        )
    elif game == "suspended":
        assert {"global:150", "global:151"} <= {r["field"] for r in needs}
        assert any(r["field"] == "parent:10" and r["values"] == [13] for r in rows)
    else:
        assert any(r["field"] == "scope" and r["values"] == [244] for r in needs)


def test_seeded_door(capsys, monkeypatch):
    """Derive both routes before replay, rejecting a failed independent check."""
    options = ["target/planetfall.z3", "78302", "--seed", "3", "--wait-limit"]
    replay = passes.panel.trace_report
    calls = []

    def observe(solver, story, seed, commands, *args):
        calls.append(commands)
        result = replay(solver, story, seed, commands, *args)
        if commands and len(commands) == 10:
            result["turns"][-1]["globals"] = []
        return result

    monkeypatch.setattr(passes.panel, "trace_report", observe)
    passes.main([*options, "8"])
    assert not json.loads(capsys.readouterr().out)["probes"]
    assert calls == [[]]
    calls.clear()
    passes.main([*options, "12"])
    data = json.loads(capsys.readouterr().out)
    assert calls[0] == []
    assert {tuple(c) for c in calls[1:]} == {
        ("wait",) * 9 + (cmd,) for cmd in ("p", "in")
    }
    assert {p["exit"] for p in data["probes"]} == {"property:56:25", "property:56:21"}
    for plan in data["probes"]:
        assert [30308, 31233] in plan["events"]
        assert not plan["verified"]
    assert data["passes"] == data["baseline"]

"""Check composition, callback alternatives and guarded intervention boundaries."""

from collections import Counter
from pathlib import Path
import pytest

from tools import action_model, action_study, turns
from tools.test_operator_study import SOLVER, STORY, walk


def test_composition():
    """A callback can replace an arrival and restore an earlier flag."""
    first = {
        "object": 52,
        "field": "parent",
        "before": 82,
        "after": 146,
        "callback": None,
    }
    redirect = dict(first, before=146, after=237, callback={"routine": 84678})
    flag = dict(first, field=11, before=0, after=1)
    row = {"turn": 1, "writes": [first, flag, redirect, dict(flag, before=1, after=0)]}
    counts = Counter()
    chains = turns.compare(row, {(52, "parent", 237)}, counts)
    assert chains[0] == [first, redirect]
    assert counts["repeated"] == 2 and counts["callback_writes"] == 1
    assert counts["verified"] == 1 and not counts["other"]
    with pytest.raises(ValueError, match="inconsistent"):
        turns.compare(row, {(52, "parent", 146)}, Counter())
    with pytest.raises(ValueError, match="discontinuous"):
        turns.compose([first, first])


def test_dispatch():
    """Direct object removal and destination overrides survive grounding."""
    compiled = action_model.compile_model(Path("target/planetfall.z3"), SOLVER)
    rows = {
        i: list(action_model.predict(compiled, cmd, [[52, room]]))
        for i, (cmd, room) in enumerate(
            [("w", 82), ("take second board", 131), ("extend ladder", 64)]
        )
    }
    generated = turns.compile_outcomes(rows)
    assert [generated[i][0] for i in rows] == ["redirect", "transfer", "toggle"]
    assert {w["after"] for w in generated[0][1]} == {146, 237, 3}
    assert {
        "object": 198,
        "field": 4,
        "after": 0,
        "mask": 255,
        "guards": [],
    } in generated[1][1]
    counts = Counter()
    report = {}
    turns.score(rows[2], {(104, 16, 0)}, {(104, 16, 1)}, counts, report)
    assert report["outcome"]["matched"] == [[104, 16, 1]]
    assert counts["toggle_matched"] == 1


def test_independent_payloads():
    """Neither an unknown initial parent nor a poisoned delta supplies the result."""
    compiled = action_model.compile_model(STORY, SOLVER)
    model = walk()
    model["rules"][0]["cmd"] = "take leaflet"
    rows = {0: list(action_model.predict(compiled, "take leaflet", [[44, 64]]))}
    dropped, recovered, count = action_study.intervene(
        model, rows, {44: 64}, ["transfer"]
    )
    assert count == 1
    assert dropped["rules"][0]["outcomes"] == []
    rule = recovered["rules"][0]
    assert not rule["changes"]
    assert rule["outcomes"] == [
        {
            "object": 76,
            "field": 4,
            "mask": 255,
            "after": 44,
            "guards": [{"object": 76, "field": 2, "mask": 64, "after": 64}],
        }
    ]
    for command in ("take lamp", "look", "north"):
        assert turns.alternatives(
            list(action_model.predict(compiled, command, [[44, 64]]))
        ) == (None, [])


def test_event_counter():
    """A PC shared by callbacks must remain attributed to its own dispatch."""
    callback = {"call_pc": 5, "routine": 22}
    counter = {
        "callback": callback,
        "tests": [{"pc": 31}],
        "subsequent_writes": [33, 34],
    }
    turn = {
        "writes": [
            {"pc": 33, "callback": callback},
            {"pc": 34, "callback": dict(callback, routine=41)},
        ],
        "counters": [counter, dict(counter, tests=[])],
    }
    (observed,) = turns.counter_writes(turn)
    assert observed["object_sites"] == [33]

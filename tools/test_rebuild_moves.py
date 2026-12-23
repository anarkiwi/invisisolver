"""Check fragment matching independently of withheld operator payloads."""

import json
from pathlib import Path

import pytest

from tools import action_model, rebuild_moves
from tools.test_constraints import rule


def compiled(*rows):
    """Supply the exit portion of a compiled binary."""
    return None, {"exits": {str(i): row for i, row in enumerate(rows)}}


def test_forced_visits():
    """Only one pairing of repeated visits avoids closing a cycle."""
    model = {
        "rules": [
            rule(0, "out", 3, destination=4),
            rule(1, "enter", 1, destination=2),
            rule(2, "back", 3, destination=2),
        ]
    }
    binary = compiled({"object": 2, "to": 3, "directions": ["e", "east"]})
    rebuilt, report = rebuild_moves.recover(model, {44: 1}, binary)
    assert json.loads(json.dumps(report))["inserted"] == 2
    rules = rebuilt["rules"]
    assert [r["cmd"] for r in rules[3:]] == ["e", "e"]
    assert [r["requires"] for r in rules] == [[3], [], [4], [2], [1]]
    assert len(model["rules"]) == 3
    assert rebuild_moves.recover(rebuilt, {44: 1}, binary)[1]["inserted"] == 0


def test_callback():
    """Reach a guarded room through a compiled room-entry callback."""
    binary = action_model.compile_model(
        Path("target/planetfall.z3"), Path("target/release/invisisolver")
    )
    consumer = rule(0, "out", 237, destination=200)
    consumer["locations"] = [[52, 237]]
    consumer["changes"][0]["object"] = 52
    rebuilt, report = rebuild_moves.recover({"rules": [consumer]}, {52: 82}, binary)
    assert report["inserted"] == 1
    move = rebuilt["rules"][1]
    assert move["locations"] == [[52, 82]] and move["changes"][0]["after"] == 237
    (parse,) = action_model.predict(binary, move["cmd"], move["locations"])
    assert any(r["to"] == 237 for r in parse["writes"][0]["redirects"])


@pytest.mark.parametrize(
    "rows",
    [
        [{"object": 1, "to": 2, "directions": ["e"], "door": 5}],
        [
            {
                "object": 1,
                "to": 4,
                "directions": ["e"],
                "redirects": [{"to": 2, "object": {"word": 22}}],
            }
        ],
        [{"object": 1, "to": 2, "directions": [word]} for word in ("e", "s")],
    ],
)
def test_no_unique_exit(rows):
    """A guard alone cannot justify a conditional or ambiguous exit."""
    model = {"rules": [rule(0, "look", 2)]}
    result, report = rebuild_moves.recover(model, {44: 1}, compiled(*rows))
    assert result == model and report["unresolved"]


def test_ambiguous_pairing():
    """Two equally feasible pairings produce no arbitrary precedence edges."""
    model = {
        "rules": [
            rule(0, "one", 1, destination=3),
            rule(1, "two", 2, destination=3),
            rule(2, "a", 4, destination=2),
            rule(3, "b", 4, destination=5),
        ]
    }
    result, report = rebuild_moves.recover(
        model, {44: 1}, compiled({"object": 3, "to": 4, "directions": ["w"]})
    )
    assert result == model
    assert report["unresolved"][0]["reason"] == "ambiguous exit matching"

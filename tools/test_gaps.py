"""Check missing-move inference on retained location guards alone."""

import networkx as nx
import pytest

from tools import gaps, panel


def model(*rows):
    """Build dense native rules with explicit prerequisites."""
    return {
        "rules": [
            dict(panel.action(cmd, [[9, room]], []), id=i, requires=parents)
            for i, (cmd, room, parents) in enumerate(rows)
        ]
    }


def exits():
    """Two direct exits and an indirect route."""
    graph = nx.DiGraph()
    graph.add_edge(1, 2, cmd="east")
    graph.add_edge(2, 3, cmd="north")
    return graph


def test_parallel():
    """A single insertion separates parallel work on both sides of a move."""
    stripped = model(
        ("take", 2, [2, 3]), ("open", 2, [2, 3]), ("read", 1, []), ("look", 1, [])
    )
    recovered, stage = gaps.recover(stripped, {9: 1}, exits())
    assert stage == "inserted"
    assert [r["requires"] for r in recovered["rules"]] == [[4], [4], [], [], [2, 3]]
    move = recovered["rules"][-1]
    assert move["cmd"] == "east" and move["locations"] == [[9, 1]]
    assert move["changes"] == [
        {"object": 9, "field": 4, "mask": 255, "before": 1, "after": 2}
    ]
    assert stripped["rules"][0]["requires"] == [2, 3]
    assert gaps.recover(recovered, {9: 1}, exits()) == (recovered, "no_gap")


def test_first():
    """Initial state supplies the origin even for a missing first move."""
    stripped = model(("look", 2, []))
    result, stage = gaps.recover(stripped, {9: 1}, exits())
    assert stage == "inserted"
    assert result["rules"][1]["requires"] == []
    assert result["rules"][0]["requires"] == [1]


def test_arrival():
    """A timed arrival supersedes the observed intermediate location."""
    stripped = model(("ride", 1, []), ("look", 3, [0]))
    travel = stripped["rules"][0]
    travel["changes"] = [{"object": 9, "field": 4, "before": 1, "after": 5}]
    travel["arrival"] = [9, 2]
    recovered, stage = gaps.recover(stripped, {9: 1}, exits())
    assert stage == "inserted"
    assert recovered["rules"][-1]["cmd"] == "north"
    assert recovered["rules"][-1]["requires"] == [0]


@pytest.mark.parametrize(
    ("rows", "expected"),
    [
        ([("read", 1, [])], "no_gap"),
        ([("look", 3, [])], "no_exit"),
        ([("robot,look", 2, [])], "no_exit"),
        ([("read", 1, []), ("take", 2, [])], "ambiguous"),
        ([("open", 2, []), ("take", 3, [0])], "ambiguous"),
    ],
)
def test_decline(rows, expected):
    """Do not invent timing, robot dispatch, or unsupported paths."""
    stripped = model(*rows)
    assert gaps.recover(stripped, {9: 1}, exits()) == (stripped, expected)


@pytest.mark.parametrize("writer", [0, 1])
def test_unordered(writer):
    """Neither ordering of incomparable guard and movement is justified."""
    stripped = model(("go", 1, []), ("look", 1, []))
    stripped["rules"][writer]["arrival"] = [9, 2]
    assert gaps.recover(stripped, {9: 1}, exits()) == (stripped, "ambiguous")


def test_two_gaps():
    """An independent second discontinuity violates the single-move model."""
    stripped = model(("ride", 2, []), ("read", 2, [0]))
    stripped["rules"][0]["arrival"] = [9, 1]
    assert gaps.recover(stripped, {9: 1}, exits()) == (stripped, "ambiguous")


def test_independent_actor():
    """An unrelated action supplies neither a location nor an ordering edge."""
    stripped = model(("look", 2, []), ("read", 1, []))
    stripped["rules"][1]["locations"] = [[10, 1]]
    result, stage = gaps.recover(stripped, {9: 1, 10: 1}, exits())
    assert stage == "inserted"
    assert [r["requires"] for r in result["rules"]] == [[2], [], []]

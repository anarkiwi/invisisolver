"""Exercise the same containment relations in concrete and regressed states."""

import pytest

from tools.containment import Forest
from tools import location_ir
from tools.location_plan import Arc, Table


def test_vehicle():
    """A carried bag changes rooms when its owner's vehicle moves."""
    state = {"parent:2": 1, "parent:3": 2, "parent:4": 3, "parent:5": 4, "parent:6": 1}
    tree = Forest(state, {1, 7})
    assert tree.possesses(3, 5)
    assert tree.accessible(3, 5, {2})
    assert not tree.accessible(3, 5, {4})
    assert not tree.accessible(3, 6, {2})
    with pytest.raises(ValueError):
        tree.move(2, 5)
    tree.move(2, 7)
    assert tree.location(5) == 7 and tree.contents[1] == {6}
    tree.move(4, 0)
    assert tree.location(5) == 0 and not tree.possesses(3, 5)
    with pytest.raises(ValueError):
        Forest({"parent:2": 3, "parent:3": 2}).location(2)
    table = Table([Arc(1, 7, {"effects": {"parent:2": 7}})], state, {1, 7})
    assert table.solve(1, 7, [("within:5", [7], True)], 5)["path"] == [0]
    assert table.solve(1, 7, [("within:5", [1], True)], 5)["status"] == "exhausted"


def test_access():
    """A closed bag satisfies possession before access."""
    table = Table(
        [
            Arc(1, 1, {"effects": {"open": 1}}),
            Arc(1, 1, {"effects": {"parent:3": 2}}, cost=2),
        ],
        {"parent:3": 4, "parent:4": 2, "parent:2": 1, "open": 0},
        {1},
        {4: [("open", [1], True)]},
    )
    assert table.solve(1, 1, [("within:3", [2], True)], 10)["path"] == []
    assert table.solve(1, 1, [("access:3", [2], True)], 10)["path"] == [0]
    with pytest.raises(ValueError):
        table.solve(1, 1, [("within:3", [2], False)], 10)


def test_reader():
    """The second insertion must regress through ejection of the first film."""

    def insert(item):
        return Arc(
            1,
            1,
            {"guards": [("child:239", [0], True)], "effects": {f"parent:{item}": 239}},
        )

    state = {"parent:18": 239, "parent:162": 1, "child:239": 18}
    swap = Table(
        [insert(18), insert(162), Arc(1, 1, {"effects": {"parent:18": 1}})], state
    )
    assert swap.solve(1, 1, [("parent:162", [239], True)], 20)["path"] == [2, 1]
    assert swap.solve(1, 1, [("child:239", [0], False)], 20)["path"] == []
    assert swap.solve(1, 1, [("child:239", [0], True)], 20)["path"] == [2]
    both = [(f"parent:{i}", [239], True) for i in (18, 162)]
    assert swap.solve(1, 1, both, 20)["status"] == "exhausted"


def test_cycle():
    """A parent can enter its child only after detaching it."""
    moves = [
        {"parent:2": 3},
        {"parent:3": 1},
        {"parent:2": 3, "parent:3": 2},
        {"parent:2": 2},
    ]
    state = {"parent:2": 1, "parent:3": 2}
    table = Table([Arc(1, 1, {"effects": m}) for m in moves], state, {1})
    assert table.solve(1, 1, [("parent:2", [3], True)], 10)["path"] == [1, 0]
    assert len(table.arcs) == 2
    simultaneous = Table(
        [Arc(1, 1, {"effects": {"parent:2": 3, "parent:3": 1}})], state, {1}
    )
    assert simultaneous.solve(1, 1, [("parent:2", [3], True)], 10)["cost"] == 1


def test_inferred_access():
    """Protect an initially held bag even if the planner never writes its parent."""
    opened = ["attribute:4:11", [1], True]
    insert = {"guards": [opened], "effects": {"parent:3": 4}}
    state = {"parent:4": 2, "parent:3": 1, "parent:2": 1, opened[0]: 0}
    table = Table(
        [Arc(1, 1, {"effects": {opened[0]: 1}}), Arc(1, 1, insert)],
        state,
        {1},
        location_ir.boundaries([insert], 11),
    )
    result = table.solve(1, 1, [("access:3", [2], True)], 10)
    assert result["path"] == [0, 1]
    needs = location_ir.interfaces(table, result["path"], result["bindings"])
    assert needs[0]["parent:4"] == {2}
    assert needs[-1][opened[0]] == {1}

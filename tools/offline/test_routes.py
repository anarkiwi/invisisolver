"""Synthetic exit records and V3 control flow for the movement projection."""

import pytest

from .routes import Route, routes
from .test_model import _op


def _ir(*exits):
    base = {"object": 9, "reader": 89, "direction": 5}
    return {
        "version": 3,
        "routines": [],
        "exits": {
            "directions": [{"number": 5, "words": ["across", "ac"]}],
            "exits": [{**base, **edge} for edge in exits],
        },
    }


def _routine(*ops):
    ir = _ir({"kind": "routine", "routine": 80, "returns": [12]})
    ir["routines"].append({"id": 80, "entry": 81, "instructions": ops})
    return ir


def test_exit_records():
    """Require a recognized direction, a destination and the correct polarity."""
    ir = _ir(
        {"kind": "text"},
        {"kind": "to", "direction": 8, "to": 15},
        {"kind": "to", "to": 11},
        {"kind": "global", "global": 70, "to": 6},
        {
            "kind": "attribute",
            "attribute": {"object": 8, "number": 7, "set": False},
            "to": 6,
        },
    )
    assert list(routes(ir)) == [
        Route(9, 11, "ac", 89),
        Route(9, 6, "ac", 89, ((("global", 70), 0, False),)),
        Route(9, 6, "ac", 89, ((("flag", 8, 7), 0, True),)),
    ]
    ir["version"] = 4
    with pytest.raises(ValueError, match="V3"):
        list(routes(ir))


def test_guarded_return():
    """Failure writes are absent from moves and zero returns are not rooms."""
    ir = _routine(
        _op(81, "jz", "v25", branch="rfalse"),
        _op(82, "test_attr", 41, 4, branch=85),
        _op(83, "store", 17, 42),
        _op(84, "ret", 0),
        _op(85, "ret", 12),
    )
    guards = ((("global", 25), 0, False), (("flag", 41, 4), 1, True))
    assert list(routes(ir)) == [Route(9, 12, "ac", 89, guards)]


def test_write_before_test():
    """Substitute writes into later branches and keep only the last value."""
    ir = _routine(
        _op(81, "jin", 11, 6, branch="rfalse"),
        _op(82, "je", 7, "v30", branch="rfalse"),
        _op(83, "remove_obj", 11),
        _op(84, "insert_obj", 11, 4),
        _op(85, "store", 30, 7),
        _op(86, "je", "v30", 7, branch=89),
        _op(87, "rtrue"),
        _op(89, "set_attr", 6, 1),
        {**_op(90, "jump"), "successors": [96]},
        _op(96, "ret", 12),
    )
    guards = ((("parent", 11), 6, False), (("global", 30), 7, False))
    effects = ((("parent", 11), 4), (("global", 30), 7), (("flag", 6, 1), 1))
    assert list(routes(ir)) == [Route(9, 12, "ac", 89, guards, effects)]


def _count():
    call = _op(82, "call", 50, 8, store=0)
    call["call"] = {"targets": [100], "arguments": [{"small": 8}]}
    test = _op(83, "jl", "v0", 5, branch="rfalse")
    test["origins"] = [[{"result": 82}], [{"constant": 5}]]
    test["branch"]["when"] = False
    ir = _routine(
        _op(81, "get_child", "v27", store=3, branch=82),
        call,
        test,
        _op(84, "test_attr", 2, 7, branch=86),
        _op(85, "clear_attr", 2, 11),
        _op(86, "ret", 12),
    )
    ir["routines"].append(
        {
            "id": 100,
            "entry": 107,
            "locals": [0, 0, 0],
            "instructions": [
                _op(107, "get_child", "v1", store=2, branch=109),
                _op(108, "ret", "v3"),
                _op(109, "inc", 3),
                _op(110, "get_sibling", "v2", store=2, branch=109),
                _op(111, "ret", "v3"),
            ],
        }
    )
    return ir


def test_counted_gate():
    """Branch-local writes survive the join at the destination return."""
    load = (("count_lt", 8, 5), 1, True)
    flag = ("flag", 2, 7)
    assert set(routes(_count())) == {
        Route(9, 12, "ac", 89, (load, (flag, 1, True))),
        Route(9, 12, "ac", 89, (load, (flag, 0, True)), ((("flag", 2, 11), 0),)),
    }


@pytest.mark.parametrize("index,op", [(0, "get_parent"), (2, "dec"), (3, "get_child")])
def test_unproven_loop(index, op):
    """A different traversal or reduction cannot justify a cardinality gate."""
    ir = _count()
    ir["routines"][1]["instructions"][index]["op"] = op
    paths = list(routes(ir))
    assert len(paths) == 2
    for path in paths:
        assert path.partial
        assert [key for key, _, _ in path.guards] == [("flag", 2, 7)]


def test_partial():
    """A dynamic return or missing routine can use an uncertain IR destination."""
    for ir in (_routine(_op(81, "ret", "v5")), _routine()):
        assert list(routes(ir)) == [Route(9, 12, "ac", 89, partial=True)]


def test_cycle():
    """Revisiting the same state in a loop cannot produce a new destination."""
    ir = _routine(
        _op(81, "jz", "v16", branch=83),
        {**_op(82, "jump"), "successors": [81]},
        _op(83, "jz", "v16", branch="rtrue"),
        _op(84, "ret", 5),
    )
    assert list(routes(ir)) == [Route(9, 1, "ac", 89, ((("global", 16), 0, True),))]


def test_global_destinations():
    """Equality to a returned global excludes other constant candidates."""
    ir = _routine(
        _op(81, "je", "v25", 12, branch=83),
        _op(82, "rfalse"),
        _op(83, "ret", "v25"),
    )
    ir["exits"]["exits"][0]["returns"].append(14)
    assert list(routes(ir)) == [Route(9, 12, "ac", 89, ((("global", 25), 12, True),))]

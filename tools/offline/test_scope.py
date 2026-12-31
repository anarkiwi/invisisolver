"""Synthetic noun search, containment and room predicates with distinct flags."""

import pytest

from .scope import Scope
from .test_model import _op


def _ins(pc, op, *args, source=None, guards=(), **kwargs):
    ins = _op(pc, op, *args, **kwargs)
    ins["origins"] = [[a] for a in ins["operands"]]
    if op == "call":
        ins["call"] = {"targets": [2 * args[0]]}
    if source:
        ins["origins"][int(op == "call")] = [{"result": n} for n in source]
    ins["guards"] = [{"pc": abs(n), "when": n > 0} for n in guards]
    if "branch" in ins and isinstance(kwargs["branch"], int):
        ins["branch"] = {"to": abs(kwargs["branch"]), "when": kwargs["branch"] > 0}
    return ins


def _program():
    children = (40, 45)
    bodies = [
        [
            _ins(20, "sread", "v66", "v67"),
            _ins(21, "call", 30, "v88", store=99),
            _ins(22, "jz", "v99", branch=24),
            _ins(23, "call", 15, "v88", guards=(-22,)),
            _ins(24, "call", 40, "v7"),
        ],
        [
            _ins(30, "call", 20, "v1"),
        ],
        [
            _ins(40, "get_child", "v1", store=2),
            _ins(41, "call", 25, "v2", source=children),
            _ins(42, "test_attr", "v2", 23, branch=44, source=children),
            _ins(43, "test_attr", "v2", 21, branch=-45, source=children),
            _ins(44, "call", 20, "v2", source=children),
            _ins(45, "get_sibling", "v2", store=2, branch=41),
        ],
        [
            _ins(50, "test_attr", "v1", 29, branch="rfalse"),
            _ins(51, "get_prop_addr", "v1", 7, guards=(-50,)),
            _ins(52, "test_attr", "v1", "v44", branch="rtrue", guards=(-50,)),
        ],
        [
            _ins(60, "store", 44, 6),
            _ins(61, "test_attr", "v1", 6, branch=-64),
            _ins(62, "store", 2, 1, guards=(61,)),
            _ins(63, "ret", "v2"),
            _ins(64, "call", 20, "v1"),
        ],
        [
            _ins(80, "get_parent", "v1", store=3),
            _ins(81, "test_attr", "v3", 21, branch="rfalse", source=(80,)),
            _ins(82, "call", 40, "v3", source=(80,), guards=(81,)),
        ],
        [
            _ins(89, "store", 3, "v99"),
            _ins(90, "get_prop_addr", "v88", "v15"),
            _ins(91, "call", 30, "v88", store=99),
            _ins(92, "jz", "v99", source=(91,)),
            _ins(93, "jz", "v3"),
            _ins(94, "random", 9, guards=(92, 93)),
            _ins(95, "random", 9, guards=(92,)),
        ],
    ]
    bodies[-2][1]["branch"]["when"] = False
    bodies[-1][4]["origins"][0] = [{"variable": 99}]
    return {
        "routines": [{"id": body[0]["pc"], "instructions": body} for body in bodies],
        "exits": {"readers": [{"at": 90}]},
    }, {i["pc"]: i for body in bodies for i in body}


def test_scope():
    """Recursive ascent requires access even when the parser can see through a wall."""
    ir, _ = _program()
    flags = Scope(ir)
    assert (flags.hidden, flags.open, flags.transparent) == (29, 21, 23)
    assert (flags.light, flags.lit_global) == (6, 99)
    assert flags.dark_random == (94,)


@pytest.mark.parametrize(
    "broken", ["guard", "predicate", "filter", "room", "result", "wrapper", "argument"]
)
def test_independent_lighting(broken):
    """Wrong polarity, object or noun filter prevents inference of room lighting."""
    ir, ops = _program()
    if broken == "guard":
        ops[23]["guards"][0]["when"] = True
    elif broken == "predicate":
        ops[62]["guards"][0]["when"] = False
    elif broken == "filter":
        ops[60]["operands"][0] = {"small": 45}
    elif broken == "room":
        ops[90]["operands"][0] = {"variable": 77}
    elif broken == "wrapper":
        ops[30]["origins"][1] = [{"variable": 3}]
    elif broken == "argument":
        ops[64]["origins"][1] = [{"variable": 3}]
    else:
        ops[63]["operands"][0] = {"variable": 3}
    flags = Scope(ir)
    assert flags.light is None and flags.lit_global is None and not flags.dark_random
    assert flags.hidden == 29


def test_wrong_ancestor():
    """The tested parent must be that of the recursively inspected object."""
    ir, ops = _program()
    ops[80]["origins"][0] = [{"variable": 9}]
    flags = Scope(ir)
    assert flags.open is None and flags.transparent is None
    assert flags.hidden == 29


def test_wrong_recursive_argument():
    """An arbitrary call to a predicate is insufficient without child enumeration."""
    ir, ops = _program()
    ops[44]["origins"][1] = [{"variable": 2}]
    flags = Scope(ir)
    assert flags.hidden is None and flags.transparent is None
    assert flags.open == 21

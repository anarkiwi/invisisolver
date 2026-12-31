"""Small V3 programs with concrete or symbolic input and a specified terminal PC."""

import json
import sys

import pytest

from .__main__ import main
from .model import Program


def _op(pc, op, *args, store=None, branch=None):
    ins = {
        "pc": pc,
        "op": op,
        "next": pc + 1,
        "operands": [
            {"variable": int(a[1:])} if isinstance(a, str) else {"large": a}
            for a in args
        ],
        "store": store,
    }
    if branch is not None:
        ins["branch"] = {"when": True, "to": branch}
    return ins


def _example():
    data = [0] * 320
    data[128] = 15
    data[160] = 2
    body = [
        _op(200, "sread", 128, 160),
        _op(201, "loadw", 160, 1, store=0),
        _op(202, "je", "v0", 242, branch=204),
        _op(203, "quit"),
        _op(204, "store", 17, 42),
        _op(205, "quit"),
    ]
    ir = {
        "version": 3,
        "story": {"sha256": "example"},
        "initial_memory": {
            "bytes": data,
            "initial_pc": 200,
            "globals": 64,
            "static_base": 192,
        },
        "dictionary": [{"address": 232, "text": "out"}, {"address": 242, "text": "in"}],
        "routines": [{"id": 200, "entry": 200, "locals": [], "instructions": body}],
    }
    goal = {
        "win": {"all": ["pc=cd", "score=42"]},
        "story_sha256": "example",
        "never": "global:2>0",
    }
    return ir, goal


def _solve(ir, goal):
    model = Program(ir, goal, 1)
    model.compile()
    return model.query(10000, 10)


def test_symbolic_input():
    """Only one dictionary address permits control to reach the score assignment."""
    result = _solve(*_example())
    assert result["status"] == "sat", result
    assert result["inputs"][0].split()[0] == "in"


@pytest.mark.parametrize(("value", "expected"), [(1, "unsat"), (65535, "sat")])
def test_forbidden(value, expected):
    """The oracle treats the forbidden counter as a signed word."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "store", 18, value),
        _op(201, "store", 17, 42),
        _op(202, "quit"),
    ]
    goal["win"]["all"][0] = "pc=ca"
    assert _solve(ir, goal)["status"] == expected


def test_no_memory():
    """Do not silently treat omitted initial data as zero."""
    ir, goal = _example()
    del ir["initial_memory"]
    with pytest.raises(ValueError, match="initial-memory"):
        _solve(ir, goal)


def test_call_and_return():
    """The argument replaces a default, the second local retains its default."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "call", 120, 39, store=17),
        _op(201, "jz", "v17", branch="rfalse"),
        {**_op(202, "jump"), "successors": [205]},
        _op(205, "quit"),
    ]
    ir["routines"].append(
        {
            "id": 240,
            "entry": 245,
            "locals": [9, 3],
            "instructions": [
                _op(245, "add", "v1", "v2", store=0),
                _op(246, "ret_popped"),
            ],
        }
    )
    assert _solve(ir, goal) == {"status": "sat", "inputs": []}


def test_loop_limit():
    """Reaching the target requires three executions of the same instruction."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "store", 17, 39),
        _op(201, "inc_chk", 17, 41, branch=205),
        {**_op(202, "jump"), "successors": [201]},
        _op(205, "quit"),
    ]
    model = Program(ir, goal, 1)
    model.compile()
    assert model.query(10000, 5)["status"] == "unsat"
    assert model.query(10000, 6) == {"status": "sat", "inputs": []}


def test_dynamic_call():
    """A computed target and a popped argument must preserve the caller's stack."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "push", 40),
        _op(201, "store", 1, 120),
        _op(202, "call", "v1", "v0", store=0),
        _op(203, "add", "v0", 1, store=17),
        _op(204, "print"),
        _op(205, "quit"),
    ]
    ir["routines"].append(
        {
            "id": 240,
            "entry": 243,
            "locals": [0],
            "instructions": [_op(243, "inc", 1), _op(244, "ret", "v1")],
        }
    )
    assert _solve(ir, goal) == {"status": "sat", "inputs": []}


def test_random():
    """A reset repeats the first seeded draw. Negative small operands use counting mode."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "random", 65533, store=1),
        _op(201, "random", 4, store=1),
        _op(202, "random", 4, store=2),
        _op(203, "random", 0, store=3),
        _op(204, "random", 100, store=17),
        _op(205, "quit"),
    ]
    goal["win"]["all"][1] = "score=47"
    assert _solve(ir, goal)["status"] == "sat"
    ir["routines"][0]["instructions"][4] = _op(204, "add", "v1", "v2", store=17)
    goal["win"]["all"][1] = "score=3"
    assert _solve(ir, goal)["status"] == "sat"


def test_indirection():
    """A stored word, byte overwrite, and indirect load feed a signed comparison."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "storew", 64, 1, 65535),
        _op(201, "load", 17, store=1),
        _op(202, "jl", "v1", 0, branch=204),
        _op(203, "quit"),
        _op(204, "storeb", 66, 0, 0),
        _op(205, "loadb", 66, 1, store=17),
        _op(206, "quit"),
    ]
    goal["win"]["all"] = ["pc=ce", "score=255"]
    assert _solve(ir, goal)["status"] == "sat"


def test_cli(monkeypatch, tmp_path, capsys):
    """The CLI prints its model as JSON and exits nonzero if the bound is insufficient."""
    ir, goal = _example()
    source = tmp_path / "ir"
    end = tmp_path / "goal"
    source.write_text(json.dumps(ir), encoding="utf-8")
    end.write_text(json.dumps(goal), encoding="utf-8")
    for limit in ("1", "5"):
        monkeypatch.setattr(
            sys,
            "argv",
            [
                "offline",
                str(source),
                str(end),
                "--seed",
                "1",
                "--timeout-ms",
                "10000",
                "--steps",
                limit,
            ],
        )
        if limit == "1":
            with pytest.raises(SystemExit, match="1"):
                main()
            assert json.loads(capsys.readouterr().out)["status"] == "unsat"
        else:
            main()
            assert json.loads(capsys.readouterr().out)["inputs"][0].split()[0] == "in"


def test_two_reads():
    """The score combines values from separate, ordered lines sharing a parse buffer."""
    ir, goal = _example()
    ir["initial_memory"]["bytes"][160] = 1
    ir["routines"][0]["instructions"] = [
        _op(200, "sread", 128, 160),
        _op(201, "loadw", 160, 1, store=1),
        _op(202, "sread", 128, 160),
        _op(203, "loadw", 160, 1, store=2),
        _op(204, "sub", "v1", "v2", store=17),
        _op(205, "quit"),
    ]
    goal["win"]["all"][1] = "score=10"
    assert _solve(ir, goal) == {"status": "sat", "inputs": ["in", "out"]}
    goal["win"]["all"][1] = "score=-10"
    assert _solve(ir, goal) == {"status": "sat", "inputs": ["out", "in"]}


def test_reject_extra_guidance():
    """Only the terminal and safety predicates can accompany the story identity."""
    ir, goal = _example()
    goal["milestones"] = [{"id": "first", "reach": "pc=c9"}]
    with pytest.raises(ValueError, match="only the ending"):
        Program(ir, goal, 1)


def test_input_separators():
    """A separator may be a token by itself but splits a longer word."""
    ir, goal = _example()
    data = ir["initial_memory"]["bytes"]
    data[8:10] = [0, 220]
    data[220:222] = [1, ord(".")]
    ir["dictionary"][1]["text"] = "i.n"
    assert _solve(ir, goal)["status"] == "unsat"
    ir["dictionary"][1]["text"] = "."
    assert _solve(ir, goal)["inputs"][0].split()[0] == "."


def test_verified_store_address():
    """Both stack references in the IR address use the frame before the first pop."""
    ir, goal = _example()
    ir["routines"][0]["instructions"] = [
        _op(200, "push", 1),
        _op(201, "push", 64),
        _op(202, "storew", "v0", "v0", 42),
        _op(203, "quit"),
        _op(205, "quit"),
    ]
    goal["win"]["all"][0] = "pc=cb"
    terms = [{"scale": depth + 1, "source": {"stack": depth}} for depth in (0, 1)]
    site = {
        "routine": 200,
        "pc": 202,
        "width": 2,
        "address": {"offset": 0, "terms": terms},
    }
    ir["schema"] = [1, 8]
    ir["dependencies"] = {"table_writes": {"end": 192, "sites": [site]}}
    assert _solve(ir, goal) == {"status": "sat", "inputs": []}
    site["address"]["terms"][1]["scale"] = 1
    with pytest.raises(ValueError, match="mismatch"):
        _solve(ir, goal)

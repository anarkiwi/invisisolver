"""Synthetic receiver dispatch, room callbacks and co-occurring V3 effects."""

from . import effects


def _op(pc, op, *args, branch=None, guards=(), store=None):
    """Negative operands denote variables, negative branch labels invert the test."""
    operands = [{"variable": -a} if a < 0 else {"small": a} for a in args]
    ins = {
        "pc": pc,
        "op": op,
        "next": pc + 1,
        "store": store,
        "operands": operands,
        "successors": [] if op.startswith("ret") else [pc + 1],
        "guards": [{"pc": abs(at), "when": at > 0} for at in guards],
    }
    if branch:
        ins["branch"] = {"when": branch > 0, "to": abs(branch)}
        ins["successors"].append(abs(branch))
    if op == "call" and args[0] > 0:
        ins["call"] = {"targets": [args[0] * 2]}
    return ins


def _world(*body):
    return {
        "dependencies": {
            "bindings": {"19": ["direct"], "20": ["action"], "21": ["direct", "actor"]}
        },
        "routines": [{"id": 100, "instructions": list(body)}],
        "objects": [{"id": 8, "fields": [{"property": 4, "candidate_routine": 100}]}],
    }


def test_cowrites():
    """Do not combine effects across calls, gaps or guard changes."""
    ir = _world(
        _op(101, "store", 43, 5),
        _op(102, "call", 85),
        _op(103, "set_attr", -19, 4),
        _op(104, "insert_obj", -19, -16),
        _op(105, "put_prop", -19, 6, 7),
        _op(106, "store", 43, 6),
        _op(107, "clear_attr", -21, 6),
        _op(108, "remove_obj", 5),
        _op(112, "clear_attr", -19, 3),
    )
    form = {"action": 7, "verbs": ["mark"]}
    pattern = {
        "syntax": 3,
        "pc": 103,
        "change": {"flag": ["direct", 4, True]},
        "conditions": [],
    }
    links = {"forms": {"2": {"action": 1}, "3": form}, "patterns": [pattern]}
    [(source, grammar, changes)] = effects.templates(ir, links)
    assert source["pc"] == 103 and grammar["verbs"] == ["mark"]
    assert changes == (
        ("flag", "direct", 4, 1),
        ("parent", "direct", "room"),
        ("property", "direct", 6, 7),
        ("global", 43, 6),
        ("parent", {"fixed": 5}, {"fixed": 0}),
    )


def test_receiver():
    """An unindexed grammar row is linked by action number and receiver identity."""
    ir = _world(
        _op(101, "je", -20, 2, 7, branch=-108),
        _op(102, "jin", -19, -16, branch=-108),
        _op(103, "test_attr", -19, 5, branch=108),
        _op(104, "store", 40, 3, guards=(101, 102, -103)),
        _op(105, "store", 40, 9),
    )
    ir["syntax"] = {"alternatives": [{"action": 7, "aliases": [{"text": "unseal"}]}]}
    links = {"forms": {"4": {"action": 1}}, "patterns": []}
    [(pattern, form, changes)] = effects.templates(ir, links)
    assert form["verbs"] == ["unseal"]
    assert pattern["pc"] == 104
    assert pattern["conditions"] == [
        {"equal": ["action", [{"fixed": 2}, {"fixed": 7}], True]},
        {"parent": ["direct", "room", True]},
        {"flag": ["direct", 5, False]},
        {"equal": ["direct", [{"fixed": 8}], True]},
    ]
    assert changes == (("global", 40, 3),)


def test_unbound_handler():
    """Ambiguous roles and unsupported tests cannot identify a dispatch action."""
    ir = _world(
        _op(101, "je", -21, 7, branch=-105),
        _op(102, "jz", -20, branch=105),
        _op(103, "test_attr", -19, -20, branch=105),
        _op(104, "store", 40, 3, guards=(101, -102, -103)),
    )
    links = {"forms": {"1": {"action": 7}}, "patterns": []}
    assert not list(effects.templates(ir, links))


def _arrival():
    ir = _world(
        _op(101, "je", -1, 6, branch=-112),
        _op(102, "test_attr", 9, 3, branch=106),
        _op(103, "clear_attr", 4, 2, guards=(101, -102)),
        _op(104, "insert_obj", 12, -16, guards=(101,)),
        _op(105, "insert_obj", 14, 7, guards=(101,)),
        _op(106, "jin", 4, 8, branch=111),
        _op(107, "set_attr", 10, 4, guards=(101, -106)),
        _op(108, "insert_obj", -2, -16, guards=(101,)),
        _op(109, "je", -1, -3, branch=111),
        _op(110, "set_attr", 7, 2, guards=(-109,)),
        _op(112, "set_attr", 9, 3, guards=(-101,)),
    )
    ir["objects"].append(
        {"id": 18, "fields": [{"property": 2, "candidate_routine": 100}]}
    )
    ir["routines"].append(
        {
            "id": 200,
            "instructions": [
                _op(201, "store", 16, -1),
                _op(202, "get_prop", -16, 4, store=2),
                _op(203, "call", -2, 6),
                _op(204, "get_prop", -16, 2, store=3),
                _op(205, "call", -2, 6),
            ],
        }
    )
    return ir


def test_entry_hooks():
    """The room, property, first argument and conditional branch must all agree."""
    ir = _arrival()
    assert list(effects.arrivals(ir)) == [(4, 6)]
    [(room, guards, extra)] = effects.hooks(ir)
    assert guards == (effects.Literal(("flag", 9, 3), 0),)
    origin = effects.Literal(effects.ROOM, 11)
    move = effects.Action(
        "cross", 33, (*guards, origin), (effects.ROOM, room), (extra,)
    )
    assert move.source == 11
    assert move.writes == ((effects.ROOM, 8), (("flag", 4, 2), 0))
    assert list(effects.intruders(ir)) == [(8, 12)]


def test_relocations():
    """Only a guarded constant move from a nullary command gives a direction."""
    ir = _arrival()
    form = {"handler": {"address": 300}, "aliases": [{"text": "leap"}], "arity": 0}
    ir["syntax"] = {
        "alternatives": [
            form,
            {**form, "arity": 1},
            {**form, "aliases": []},
            {**form, "handler": None},
        ]
    }
    ir["routines"].append(
        {
            "id": 300,
            "instructions": [
                _op(301, "je", -16, 13, branch=-305),
                _op(302, "call", 100, 8, guards=(301,)),
                _op(303, "call", 50, 7, guards=(301,)),
                _op(304, "call", 100, -2, guards=(301,)),
                _op(305, "call", 100, guards=(301,)),
                _op(306, "je", -16, -3, branch=-308),
                _op(307, "call", 100, 10, guards=(306,)),
            ],
        }
    )
    assert list(effects.relocations(ir)) == [(13, 8, "leap", 302)]


def test_reachability():
    """Unknown mutable tests permit either successor. Bound tests can exclude a loop."""
    body = [
        _op(101, "je", -20, 6, 9, branch=-105),
        _op(102, "jin", -19, 8, branch=-105),
        _op(103, "test_attr", -19, 2, branch=105),
        _op(104, "ret", 1),
        _op(105, "je", -20, 7, branch=101),
        _op(106, "ret", 0),
    ]
    ops = {i["pc"]: i for i in body}
    bindings = {19: "direct", 20: "action"}
    assert effects.reaches(ops, 104, {"action": 6}, bindings)
    assert not effects.reaches(ops, 104, {"action": 7}, bindings)
    assert effects.reaches(ops, 109, {}, bindings)
    bound = {20: 9, 19: 4}
    assert effects.permits(ops, 104, bound, {}, {})
    assert effects.permits(ops, 104, bound, {4: 8}, {(4, 2): False})
    assert not effects.permits(ops, 104, bound, {4: 8}, {(4, 2): True})
    assert not effects.permits(ops, 104, bound, {4: 6}, {})
    assert not effects.permits(ops, 104, {20: 7}, {}, {})
    assert effects.permits(ops, 109, bound, {}, {})

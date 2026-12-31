"""Synthetic concurrent collection, capacity and autonomous motion tests."""

from types import SimpleNamespace

import pytest

from .burden import Limit, recover_limit, unload
from . import deposit
from .deposit import multiple, trace, Verifier
from .effects import ROOM, Action, Literal
from .patrol import cycles, separation
from .planning import solve
from .collection import recover
from .test_transfer import _world, _links, _count_ir
from .transfer import Projection


def test_two_deposits():
    """Two distinct items must both remain inside the destination."""
    ir, end = _world()
    data = ir["initial_memory"]["bytes"]
    data[ir["objects"][-1]["offset"] + 4] = 20
    world = Projection(ir, _links(), data)
    goal = recover(_count_ir(), 80)
    targets, actions = world.regress(goal)
    stats = {}
    plan = solve(world.initial, targets, actions, 6, 2, stats=stats)
    assert stats["effect_steps"] == 5
    assert {a.text for a in plan[:3]} == {"lift gem", "lift coin", "pull lever"}
    assert plan[3].text == "through"
    assert {a.text for a in plan[4:]} == {"stow gem inside bin", "stow coin inside bin"}
    assert not solve(world.initial, targets, actions, 6, 3)
    with pytest.raises(ValueError):
        solve(world.initial, targets, actions, 6, 0)
    check = multiple(end, goal, world.actor, [5, 9])
    assert check["win"] == {
        "all": [{"all": ["in=#5:#7", "set=#5,13"]}, {"all": ["in=#9:#7", "set=#9,13"]}]
    }
    assert check["require"] == ["deposit0", "deposit1"]
    with pytest.raises(ValueError):
        multiple(end, goal, world.actor, [5, 5])


def _action(pc, effect, *requires, extra=()):
    return Action(str(pc), pc, (Literal(ROOM, 20), *requires), effect, extra)


def test_light_and_burden():
    """A light must be held and turned on. A second object consumes capacity."""
    lamp = ("parent", 1)
    cargo = ("parent", 2)
    on = ("flag", 1, 3)
    limit = Limit(4, 5, ((1, 2), (2, 3)), 6, 1)
    initial = {ROOM: 20, lamp: 20, cargo: 20, on: 0, ("limit",): limit}
    targets = [(cargo, 7), (lamp, 7)]
    actions = [
        _action(1, (lamp, 4)),
        _action(2, (on, 1), Literal(lamp, 4)),
        _action(
            3, (cargo, 4), Literal(("light", 4, 3), 1), Literal(("count_lt", 4, 2), 1)
        ),
        _action(4, (cargo, 7), Literal(cargo, 4)),
        _action(5, (lamp, 7), Literal(lamp, 4)),
    ]
    plan = solve(initial, targets, actions, 5, 2)
    assert [a.pc for a in plan[:3]] == [1, 2, 3]
    assert {a.pc for a in plan[3:]} == {4, 5}
    initial["limit",] = Limit(4, 4, limit.weights, 6, 1)
    assert not solve(initial, targets, actions, 5, 2)


def test_release():
    """Only an expendable item can be released before the next pickup."""
    ir, _ = _world()
    links = _links()
    links["forms"]["4"] = {
        "verbs": ["shed"],
        "action": 4,
        "slots": [{"preposition": None, "search_flags": ["HAVE"]}],
    }
    links["patterns"].append(
        {
            "syntax": 4,
            "pc": 104,
            "change": {"parent": ["direct", "room"]},
            "conditions": [],
        }
    )
    world = Projection(ir, links, ir["initial_memory"]["bytes"])
    world.initial["limit",] = Limit(4, 6, ((5, 2), (6, 2), (9, 2)), 6, 1, 4)
    world.initial["flag", 5, 1] = 1
    plan = [_action(i, (("parent", i), 4)) for i in (5, 6, 9)]
    plan.append(
        _action(
            10,
            (("parent", 5), 7),
            Literal(("parent", 5), 4),
            Literal(("light", 4, 1), 1),
        )
    )
    unload(world, plan, 1, 4)
    assert [a.text for a in plan] == ["5", "6", "shed tray", "9", "10"]


def _constant(n):
    return [{"constant": n}]


def _result(n):
    return [{"result": n}]


def test_weight_recognition():
    """The guarded timer updates the same property used to calculate load."""
    pair = [{"small": 4}, {"small": 3}]
    guard = [{"pc": 12, "when": True}]
    ops = [
        {"op": "get_child"},
        {"op": "get_sibling"},
        {"op": "get_prop", "operands": [{"variable": 1}, {"small": 1}]},
        {"op": "call", "call": {"targets": [1]}},
        {"op": "call", "call": {"targets": [1]}},
        {"op": "add", "origins": [_result(3), _result(4)]},
        {"op": "get_prop", "operands": pair, "origins": [_constant(4), _constant(3)]},
        {"op": "mul", "origins": [_result(6), _constant(3)]},
        {"op": "jg", "origins": [_result(5), _result(7)]},
        {"op": "add", "origins": [_result(6), _constant(1)]},
        {
            "op": "put_prop",
            "operands": pair,
            "origins": [[], [], _result(9)],
            "guards": guard,
        },
        {"op": "dec", "next": 12, "operands": [{"small": 31}]},
        {"op": "jz", "operands": [{"variable": 31}]},
        {
            "op": "store",
            "operands": [{"small": 31}],
            "origins": [[], _constant(9)],
            "guards": guard,
        },
    ]
    ir = {
        "routines": [
            {"id": 1, "instructions": [dict(op, pc=i) for i, op in enumerate(ops)]}
        ],
        "initial_memory": {"objects": 0},
        "objects": [
            {"id": 4, "properties": [{"id": 3, "data": [0], "address": 2}]},
            {"id": 5, "properties": []},
        ],
    }
    assert recover_limit(ir, bytes([0, 2, 7]), 4) == Limit(
        4, 19, ((4, 2), (5, 2)), 3, 3, 9
    )
    assert recover_limit(ir, bytes([0, 2, 7]), 5) is None


def test_patrol():
    """Recover the filtered room cycle and reject a deadline before safe entry."""
    links = _result(2) + _result(3)
    cursor = {"variable": 1}
    ops = [
        {"pc": 2, "op": "get_child", "store": 1, "operands": [{"small": 5}]},
        {"pc": 3, "op": "get_sibling", "store": 1},
        {
            "pc": 4,
            "op": "test_attr",
            "origins": [links],
            "operands": [cursor, {"small": 6}],
            "branch": {"to": 1},
        },
        {
            "pc": 5,
            "op": "insert_obj",
            "origins": [_constant(7), links],
            "operands": [{}, cursor],
            "guards": [{"pc": 4, "when": True}],
        },
    ]
    ir = {
        "objects": [{"id": 5, "child": 20}]
        + [{"id": i, "sibling": i + 1 if i < 23 else 0} for i in range(20, 24)],
        "routines": [{"instructions": ops}],
    }
    initial = {("parent", 7): 22, **{("flag", i, 6): True for i in (20, 22, 23)}}
    patrols = list(cycles(ir, initial))
    assert patrols == [(7, [22, 23, 20])]
    entry = [_action(1, (ROOM, 23))]
    assert separation(entry, patrols, 2) is None
    assert separation(entry, patrols, 3) == 2
    ops[1]["store"] = 2
    assert not list(cycles(ir, initial))


def test_guarded_arrival():
    """A move into a dark room needs the light global at the destination prompt."""
    ir, _ = _world()
    world = Projection(ir, _links(), ir["initial_memory"]["bytes"])
    world.initial["flag", 5, 3] = 1
    world.catalog["global", None].append((("global", 19, 3),))
    move = _action(
        10,
        (ROOM, 21),
        Literal(("light", 4, 3), 1),
        Literal(("global", 19), 1, False),
        Literal(("count_lt", 4, 3), 0),
    )
    needs = set(world.dependencies(move))
    assert (("parent", 5), 4, None) in needs
    assert (("flag", 5, 3), 1, 20) in needs
    assert (("global", 19), 3, 20) in needs
    check = {"milestones": [], "require": []}
    trace(check, [move], [move], lit=24)
    event = check["milestones"][0]
    assert {"not": "contents:#4<3"} in event["before"]["all"]
    assert "global:8!=0" in event["reach"]["all"]
    assert "global:8!=0" not in event["before"]["all"]


def test_refinement_budget(monkeypatch):
    """A replay mismatch at a draw permits an extra action only within budget."""
    ir, _ = _world()
    world = Projection(ir, _links(), ir["initial_memory"]["bytes"])
    action = _action(12, (("parent", 5), 4))
    idle = _action(20, (ROOM, 20))
    verifier = Verifier(SimpleNamespace(turns=1), ir, world, [action])
    monkeypatch.setattr(deposit, "schedule", lambda *_: [idle])
    assert verifier.refine([action], 0, {}) is None
    verifier.args.turns = 2
    assert verifier.refine([action], 0, {}) == [idle, action]


def test_travel_tiebreak():
    """A competing switch beyond the destination costs one extra circuit."""
    key = ("flag", 6, 2)
    target = (("parent", 5), 7)

    def at(pc, room, effect):
        return Action(str(pc), pc, (Literal(ROOM, room),), effect)

    actions = [
        at(1, 20, (ROOM, 21)),
        at(2, 21, (ROOM, 22)),
        at(3, 22, (ROOM, 20)),
        at(4, 21, (key, 1)),
        at(5, 22, (key, 1)),
        Action("stow", 6, (Literal(ROOM, 21), Literal(key, 1)), target),
    ]
    assert [a.pc for a in solve({ROOM: 20, key: 0}, [target], actions, 4)] == [1, 4, 6]

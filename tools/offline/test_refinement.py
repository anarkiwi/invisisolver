"""Refine an observed miss using a synthetic die, countdown and callback."""

import json
import subprocess
from types import SimpleNamespace

import pytest

from .burden import Limit
from .effects import Action, Literal, ROOM
from .refinement import random_sites, schedule
from .test_model import _op


def _body(*ops):
    for ins in ops:
        ins["successors"] = [ins["next"]]
    return {"id": ops[0]["pc"], "instructions": list(ops)}


def _gated(pc, op, target, subject):
    compare = _op(pc, op, "v3", "v2", branch=pc + 4)
    compare["origins"] = [[{"result": pc - 1}], [{"result": pc - 2}]]
    call = _op(pc + 4, "call", target // 2, store=0)
    call.update(call={"targets": [target]}, guards=[{"pc": pc, "when": True}])
    return (
        compare,
        _op(pc + 1, "sub", "v2", 1, store=4),
        _op(pc + 2, "put_prop", subject, 5, "v4"),
        _op(pc + 3, "rfalse"),
        call,
        _op(pc + 5, "rtrue"),
    )


def _program():
    loss = _op(400, "inc", 23)
    loss["operands"] = [{"small": 23}]
    return {
        "routines": [
            _body(_op(50, "random", 6, store=0), _op(51, "rtrue")),
            _body(
                _op(100, "jin", "v42", 15, branch=102),
                _op(101, "rfalse"),
                _op(102, "get_prop", "v42", 5, store=2),
                _op(103, "random", 6, store=3),
                *_gated(104, "je", 300, "v42")
            ),
            _body(
                _op(200, "get_prop", 9, 5, store=2),
                _op(201, "random", 100, store=3),
                *_gated(202, "jg", 400, 9)
            ),
            _body(_op(300, "put_prop", "v42", 5, 0), _op(301, "rtrue")),
            _body(loss, _op(401, "rtrue")),
            _body(_op(500, "print_ret")),
        ],
        "objects": [
            {"id": 8, "properties": [{"id": 5, "data": [0, 4]}]},
            {"id": 9, "properties": [{"id": 5, "data": [80]}]},
        ],
        "syntax": {
            "alternatives": [
                {"arity": 0, "aliases": [{"text": "spin"}], "handler": {"address": 50}},
                {"arity": 0, "aliases": [{"text": "hum"}], "handler": {"address": 500}},
            ]
        },
    }


@pytest.fixture(name="trial")
def scheduled_trial(tmp_path, monkeypatch):
    """The prefix already consumed one draw, and the rejected attempt consumes two."""
    args = SimpleNamespace(
        output=tmp_path,
        solver="solver",
        story="story",
        ir="ir",
        seed=11,
        turns=4,
        ending=tmp_path / "end.json",
    )
    args.ending.write_text(json.dumps({"never": "global:7>0"}), encoding="utf-8")
    world = SimpleNamespace(initial={("parent", 8): 11}, bindings={42: "direct"})
    place = (Literal(ROOM, 11),)
    plan = [
        Action("lift die", 50, place, (("parent", 8), 15)),
        Action("roll die", 300, place, (("property", 8, 5), 0)),
    ]
    scenario = SimpleNamespace(args=args, callback=1, ir=_program(), world=world)

    def audit(argv, **_):
        assert argv[:4] == ["solver", "story", "--audit", "ir"]
        assert argv[5] == "11" and set(argv[6].removeprefix("--watch=").split(",")) == {
            "32",
            "67",
            "c9",
        }
        lines = argv[4].read_text(encoding="utf-8").splitlines()
        assert lines in (["lift die"], ["lift die", "roll die"])
        attempt = len(lines) - 1
        visits = {"32": 1, "67": attempt, "c9": attempt * scenario.callback}
        report = {
            "random": sum(visits.values()),
            "watched": {pc: {"visits": n} for pc, n in visits.items()},
        }
        return subprocess.CompletedProcess(argv, 0, json.dumps({"coverage": report}))

    monkeypatch.setattr(subprocess, "run", audit)

    def run():
        return schedule(args, scenario.ir, world, plan, 1, random_sites(scenario.ir))

    scenario.run = run
    return scenario


def test_sites():
    """Only the draw feeding the call guard gets associated with its callee."""
    assert random_sites(_program()) == {300: [103], 301: [103], 400: [201], 401: [201]}


def test_schedule(trial):
    """Idling first avoids a callback roll of 98. A miss then lowers the target to 3."""
    trial.world.initial[("limit",)] = Limit(9, 30, (), 5, 3)
    trial.args.turns = 3
    assert trial.run() == []
    assert not hasattr(trial.world, "remaining_capacity")
    trial.args.turns = 4
    idle, retry = trial.run()
    assert trial.world.remaining_capacity == 24
    assert (idle.text, idle.pc, idle.omissions) == ("hum", 500, ("idle",))
    assert (retry.text, retry.pc, retry.omissions) == ("roll die", 103, ("random",))
    assert idle.writes == retry.writes == ((ROOM, 11),)


def test_missing_callback(trial):
    """Without an intervening random callback, there is no supported draw schedule."""
    trial.callback = 0
    assert trial.run() == []


def test_no_safe_interleaving(trial):
    """Both candidate first steps trigger the forbidden counter."""
    trial.ir["objects"][1]["properties"][0]["data"] = [4]
    assert trial.run() == []


def test_missing_idle(trial):
    """An action that also draws cannot be used as a no-op."""
    trial.ir["syntax"]["alternatives"].pop()
    with pytest.raises(ValueError, match="output-only"):
        trial.run()


@pytest.mark.parametrize(
    "broken", ["cycle", "extra", "call", "range", "property", "alias", "loss"]
)
def test_unsupported_path(trial, broken):
    """Unresolved side effects or control flow must not produce a schedule."""
    ops = {i["pc"]: i for body in trial.ir["routines"] for i in body["instructions"]}
    if broken == "cycle":
        ops[105]["successors"] = [103]
    elif broken == "extra":
        ops[105]["op"] = "mul"
    elif broken == "call":
        ops[108]["call"]["targets"].append(500)
    elif broken == "range":
        ops[103]["operands"] = [{"small": 0}]
    elif broken == "property":
        ops[106]["operands"][1] = {"small": 6}
    elif broken == "alias":
        ops[104]["operands"][1] = {"variable": 10}
    else:
        trial.args.ending.write_text("{}", encoding="utf-8")
    assert trial.run() == []


def test_unrelated_capacity(trial):
    """The callback property must be the input of the capacity expression."""
    trial.world.initial[("limit",)] = Limit(9, 30, (), 4, 3)
    assert trial.run() == []
    assert not hasattr(trial.world, "remaining_capacity")

"""Check inferred survival guards against independent native prompt states."""

import json

from tools import (
    finite_plan,
    location_ir,
    model,
    plan_study,
    recursive_hazards,
    room_history,
)


def test_survival():
    """Detect two resettable timers without reading a guide during discovery."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story, guide = plan_study.inputs(args.target, "planetfall")
    compiler, _, _, ir = location_ir.compile_story(args)
    report = recursive_hazards.recover(compiler, ir)
    assert report["menus"] == [48876]
    assert report["dispatchers"] == [49718]
    assert finite_plan.normalize(report["goals"]) == {
        key: (key, frozenset([0]), True) for key in ("global:22", "global:119")
    }
    threats = report["hazards"]
    (hunger,) = [t for t in threats if t["routine"] == 38132]
    assert hunger["basis"] == "entry"
    assert hunger["avoid"] == [["global:119", [4], False]]
    (landing,) = [t for t in threats if t["routine"] == 31524]
    assert ["parent:52", [230], True] in landing["avoid"]
    assert any(t["basis"] == "site" and not t["callback"] for t in threats)

    source = plan_study.invoke([args.solver, args.story, "--planetfall", guide, "1"])
    turns = room_history.replay(args, json.loads(source)["commands"])
    check_landing(compiler.initial, turns, landing)
    resets = {
        field
        for turn in turns
        for field, old, new in model.deltas(turn)
        if old and not new
    }
    assert {g[0] for g in report["goals"]} <= resets


def check_landing(initial, turns, landing):
    """Confirm that the observed restraint blocks the fatal impact path."""
    state = initial.copy()
    for turn in turns:
        state.update((field, new) for field, _, new in model.deltas(turn))
        if state["global:216"] == 10:
            break
    guards = finite_plan.normalize(landing["guards"])
    assert not finite_plan.satisfies(guards, state)
    assert finite_plan.satisfies(guards, state | {"parent:52": 167})


def test_distinct_escape_options():
    """A signed comparison remains compact while overlapping literals collapse."""
    bound = {"signed_gt": 0, "offset": 1}
    tests = [["room", [1, 2], True], ["room", [2], False], ["level", bound, True]]
    assert list(recursive_hazards.avoid(tests)) == [
        ["level", bound, False],
        ["room", [1], False],
    ]

"""Check literal transfer dependencies against a fresh VM history."""

import json

from tools import finite_plan, joint_actor, location_ir, model, plan_study, room_history


def test_joint_transfer():
    """Infer both commands before using the guide solely to reach the source."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story, guide = plan_study.inputs(args.target, "planetfall")
    compiler, *_ = location_ir.compile_story(args)
    plan = joint_actor.recover(compiler, "parent:46")
    assert plan and plan["room"] == 115 and plan["actor"] == 31
    assert joint_actor.recover(compiler, "parent:84") is None
    assert joint_actor.recover(compiler, "global:59") is None
    original = plan_study.invoke([args.solver, args.story, "--planetfall", guide, "1"])
    commands = json.loads(original)["commands"]
    start = commands.index("floyd, go n")
    commands[start : start + 2] = plan["commands"]
    end = commands.index("put shiny board into socket") + 1
    turns = room_history.replay(args, commands[:end])
    state = compiler.initial.copy()
    for turn in turns:
        state.update((k, v) for k, _, v in model.deltas(turn))
        offset = turn["turn"] - start
        if offset in (0, 1):
            guards = finite_plan.normalize(plan["step_guards"][offset])
            assert finite_plan.satisfies(guards, state)
        if offset == 0:
            assert finite_plan.satisfies(finite_plan.normalize(plan["guards"]), state)
            assert state[plan["dependency"]] == 0
        if offset == 1:
            assert state[plan["dependency"]] != 0
        if offset == 2:
            assert state[plan["field"]] == compiler.player
    assert state["global:59"] == 1


def test_conflicting_join():
    """A supporting effect cannot compensate for a clobbered precondition."""
    transfer = {"guards": [["x", [1], True], ["y", [2], True]]}
    assert joint_actor.join({"effects": {"x": 0}, "guards": []}, transfer) is None
    assert (
        joint_actor.join({"effects": {"x": 1}, "guards": [["y", [2], False]]}, transfer)
        is None
    )
    assert joint_actor.join({"effects": {"x": 1}, "guards": []}, transfer) == (
        "x",
        [["y", [2], True]],
    )

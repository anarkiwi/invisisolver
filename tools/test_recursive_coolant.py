"""Verify property-dependent production and counter updates in real prompt histories."""

import json

import pytest

from tools import location_ir, model, plan_study, recursive_coolant, room_history


def test_doses():
    """Only travel, supply windows and unrelated commands come from the guide."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story, guide = plan_study.inputs(args.target, "planetfall")
    compiler, arcs, _, ir = location_ir.compile_story(args)
    assert (
        recursive_coolant.recover(compiler, arcs, ir, ["global:55", [0], False]) is None
    )
    plan = recursive_coolant.recover(compiler, arcs, ir, ["global:117", [0], False])
    assert plan and (plan["source"], plan["target"]) == (252, 73)
    for seed, count in ((1, 2), (2, 3)):
        args.seed = seed
        source = plan_study.invoke(
            [args.solver, args.story, "--planetfall", guide, str(seed)]
        )
        verify(args, compiler, plan, json.loads(source)["commands"], count)


def verify(args, compiler, plan, commands, count):
    """Re-evaluate each production choice before replaying its delivery."""
    state = compiler.initial.copy()
    turns = room_history.replay(args, commands)
    start = 0
    for i, cmd in enumerate(commands):
        if cmd == "put flask under spout":
            for turn in turns[start : i + 1]:
                state.update((k, v) for k, _, v in model.deltas(turn))
            assert state[plan["counter"]] == count
            commands[i : i + 3] = recursive_coolant.produce(plan, state)
            start = i + 1
        elif cmd == "pour liquid into funnel":
            commands[i : i + 1] = plan["deliver"]
            turns = room_history.replay(args, commands)
            for turn in turns[start : i + 1]:
                state.update((k, v) for k, _, v in model.deltas(turn))
            assert state[plan["actual"]] == state[plan["request"]]
            assert state[plan["fluid"]] == int(plan["vessel"][7:])
            assert state[plan["vessel"]] == compiler.player
            count -= 1
            changes = {k: v for k, _, v in model.deltas(turns[i + 1])}
            assert changes[plan["counter"]] == count
            assert changes[plan["fluid"]] == 0
            assert bool(changes.get("global:117")) == (count == 0)
            start = i + 1
    assert count == 0
    with pytest.raises(ValueError, match="missing"):
        recursive_coolant.produce(plan, state | {plan["vessel"]: 0})

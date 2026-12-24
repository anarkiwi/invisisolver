"""Recover controls from the story independently of the assisted route."""

import json
from types import SimpleNamespace

from tools import joint_motion, location_ir, model, plan_study, room_history


def test_motion():
    """Only the arrival prefix is supplied to the verification replay."""
    args = room_history.parser_for(__doc__).parse_args([])
    story, guide = plan_study.inputs(args.target, "planetfall")
    compiler, arcs, _, _ = location_ir.compile_story(
        SimpleNamespace(story=story, solver=args.solver, seed=args.seed)
    )
    assert joint_motion.recover(compiler, arcs, ("global:3", [1], True)) is None
    result = joint_motion.recover(compiler, arcs, ("global:3", [0], True))
    assert result and result["room"] == 103
    commands = json.loads(
        plan_study.invoke([args.solver, story, "--planetfall", guide, "1"])
    )["commands"]
    prefix = commands[: commands.index("slide shuttle card through slot")]
    turns = room_history.replay(args, prefix + result["commands"] + ["w", "n"])
    assert room_history.current(turns) == 236
    assert (
        result["effects"].items()
        <= {k: v for k, _, v in model.deltas(turns[-3])}.items()
    )


def test_split_arrival():
    """Independently achievable stop and station writes do not prove arrival."""
    rows = [
        {"effects": {"location": 1}},
        {"effects": {"speed": 0, "position": 0, "lever": 0}},
    ]
    fields = {"velocity": "speed", "selector": "lever", "position": "position"}
    assert joint_motion.arrival(rows, ("location", [1], True), fields) is None

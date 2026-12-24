"""Check shuttle timing and actual passage to the opposing platform."""

import json

import pytest

from tools import planet_shuttle, plan_study, room_history


def test_schedule():
    """Asymmetric velocity steps require unequal acceleration and braking spans."""
    assert planet_shuttle.schedule(4, 2, 1) == [
        "push lever",
        "tug lever",
        "wait",
        "tug lever",
        "wait",
    ]
    with pytest.raises(ValueError, match="no stopped"):
        planet_shuttle.schedule(2, 2, 1)


def test_crossing():
    """Strip all shuttle controls and check the north exit in a fresh VM."""
    args = room_history.parser_for(__doc__).parse_args([])
    story, guide = plan_study.inputs(args.target, "planetfall")
    result = plan_study.invoke([args.solver, story, "--planetfall", guide, "1"])
    commands = json.loads(result)["commands"]
    prefix = commands[: commands.index("slide shuttle card through slot")]
    crossing = planet_shuttle.cross(args, prefix)
    assert (
        room_history.current(room_history.replay(args, prefix + crossing + ["w", "n"]))
        == 236
    )

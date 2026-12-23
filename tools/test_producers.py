"""Replay grammar-grounded parent and attribute producers in three V3 releases."""

import json
from pathlib import Path
import subprocess

import pytest

from tools import panel, producers
from tools.world import inventory

SOLVER = Path("target/release/invisisolver")


def transfer(obj, before, after):
    """The regression planner represents a parent with a full byte mask."""
    return {"object": obj, "field": 4, "mask": 255, "before": before, "after": after}


def lift(story):
    """Obtain a handler-only IR without any trace of the requested action."""
    return json.loads(subprocess.check_output([SOLVER, story, "--ir", "--handlers"]))


@pytest.mark.parametrize(
    "game,actor,room,setup,changes",
    [
        (
            "zork1",
            44,
            64,
            [],
            [
                {"object": 230, "field": 1, "mask": 16, "before": 0, "after": 16},
                transfer(76, 230, 44),
                transfer(76, 44, 64),
                transfer(76, 64, 44),
                transfer(76, 44, 230),
                {"object": 230, "field": 1, "mask": 16, "before": 16, "after": 0},
            ],
        ),
        ("planetfall", 52, 56, [], [transfer(102, 240, 52), transfer(102, 52, 56)]),
        (
            "suspended",
            152,
            138,
            ["sensa,go to sub supply room", "wait"],
            [transfer(64, 138, 152), transfer(64, 152, 138)],
        ),
    ],
)
def test_ground(game, actor, room, setup, changes):
    """Require the proposed commands to cause the exact masked writes."""
    story = Path(f"target/{game}.z3")
    ir = lift(story)
    commands = []
    for effect in changes:
        (cmd,) = producers.commands(story, ir, actor, room, effect)
        commands.append(cmd)
    turns = panel.replay_trace(SOLVER, story, 1, setup + commands)
    for turn, effect in zip(turns[len(setup) + 1 :], changes, strict=True):
        assert effect in panel.changes(turn)


def test_no_producer():
    """A grammar template alone cannot establish a missing write."""
    story = Path("target/zork1.z3")
    ir = lift(story)

    def candidates(effect):
        return list(producers.commands(story, ir, 44, 64, effect))

    assert not candidates(transfer(76, 44, 44))
    assert not candidates(transfer(76, 44, 0))
    assert not candidates(transfer(44, 64, 137))
    assert not candidates(dict(transfer(76, 0, 3), field=1, mask=3))
    assert not candidates(transfer(64, 0, 44))
    assert not candidates(transfer(76, 44, 137))
    for fn in ir["functions"].values():
        fn["effects"] = [e for e in fn["effects"] if e["op"] != "move"]
    assert not candidates(transfer(76, 230, 44))
    ir["story_sha256"] = "another release"
    with pytest.raises(ValueError, match="mismatch"):
        candidates(transfer(76, 230, 44))


def test_shared_noun():
    """Two cards in the same desk need different adjective bindings."""
    story = Path("target/planetfall.z3")
    ir = lift(story)
    room = inventory(story.read_bytes())["parent:74"]["initial"]
    for obj, adjective in [(83, "upper"), (192, "kitche")]:
        (cmd,) = producers.commands(story, ir, 52, room, transfer(obj, 74, 52))
        assert cmd.split()[1:] == [adjective, "card"]

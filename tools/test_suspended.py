"""Check the sliced handler against controlled release-eight prompt states."""

import json
from pathlib import Path

import pytest

from tools import suspended

STORY = Path("target/suspended.z3")
SOLVER = Path("target/release/invisisolver")


def test_prune(tmp_path, capsys):
    """Deleting a middle operator must preserve the remaining dependency."""
    rules = [
        {"id": i, "cmd": cmd, "goal": i == 4, "requires": [2] if i == 3 else []}
        for i, cmd in enumerate(("move", "press A circle", "take", "install", "finish"))
    ]
    path = tmp_path / "operators"
    path.write_text(json.dumps({"rules": rules}), encoding="utf8")
    suspended.main([str(path), "--prune"])
    kept = json.loads(capsys.readouterr().out)["rules"]
    assert [r["cmd"] for r in kept] == ["move", "take", "install"]
    assert kept[-1]["requires"] == [1]
    with pytest.raises(ValueError, match="pruned"):
        suspended.plan(SOLVER, STORY, {"rules": rules}, 1)


def turn(changes):
    """Create the global delta portion of a VM observation."""
    return {
        "globals": [{"global": k, "before": 0, "after": v} for k, v in changes.items()],
        "objects": [],
    }


def test_circle():
    """Recover machine guards and exercise both success and missing repairs."""
    names, compiler = suspended.lift(SOLVER, STORY)
    guards = suspended.requirements(compiler)
    assert guards == {
        "global:174": 11,
        "global:175": 59,
        "parent:10": 13,
        "global:129": 73,
    }
    rules = [
        {
            "changes": [
                {"field": 4, "object": wire, "before": actor, "after": slot},
                {"field": 4, "object": old, "before": slot, "after": actor},
            ]
        }
        for wire, old, actor, slot in [(11, 42, 144, 45), (59, 51, 152, 50)]
    ]
    assert (
        suspended.goal(names, guards, rules)
        == "in=FUSE:machine;camera:Poet;orange cable:Whiz;red cable:Sensa"
    )
    snapshot = turn({174: 11, 175: 59, 153: 3, 154: 7})
    story = STORY.read_bytes()
    assert set(suspended.reset(compiler, story, [snapshot], 73)) == {3, 7}
    with pytest.raises(ValueError, match="two-press"):
        suspended.reset(compiler, story, [snapshot, turn({174: 42})], 73)


def test_seed_transfer():
    """A learned movement must reproduce its parent change in a fresh VM."""
    data = STORY.read_bytes()
    model = {
        "story": list(data[2:4] + data[18:24] + data[28:30]),
        "seed": 1,
        "goal": "physical repairs",
        "rules": [
            {
                "id": 0,
                "cmd": "poet,ne",
                "requires": [],
                "duration": 1,
                "locations": [[146, 151]],
                "arrival": None,
                "goal": False,
                "changes": [
                    {
                        "object": 146,
                        "field": 4,
                        "mask": 255,
                        "before": 151,
                        "after": 137,
                    }
                ],
            }
        ],
    }
    schedule, turns = suspended.schedule_repairs(
        SOLVER, STORY, model, 42, "in=Poet:Angling Corridor"
    )
    assert schedule["commands"] == ["poet,ne"]
    assert ("parent:146", 151, 137) in set(suspended.deltas(turns[-1]))
    assert model["seed"] == 1


def test_selector_table():
    """A selector table requires distinct objects with a shared action handler."""
    story = bytes.fromhex("0000 0003 0005 0006 0007")
    fields = {
        "global:1": {"initial": 2},
        **{f"property:{obj}:11": {"initial": 101} for obj in (5, 6, 7)},
    }
    assert list(suspended.panels(story, fields)) == [
        suspended.Selectors("global:1", (5, 6, 7), 202)
    ]
    assert not list(suspended.panels(story[:-1] + bytes([6]), fields))
    fields["property:6:11"]["initial"] = 103
    assert not list(suspended.panels(story, fields))

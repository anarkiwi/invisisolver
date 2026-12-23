"""Distinguish structural object coverage from command-conditioned predictions."""

import json
from pathlib import Path

import pytest

from tools import finite_audit, repair_study


def _inputs(tmp_path):
    """Build a paired report and a synthetic set of structural producers."""
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    digest = repair_study.digest(story)
    move = {
        "actions": [4],
        "guards": [["parent:333", [7], False]],
        "exit": "property:6:3",
        "params": [["direct", [3], True], ["actor", [333], True]],
        "effects": {"parent:333": 7},
    }
    compiled = {
        "story_sha256": digest,
        "enabled": [0, 2, 3],
        "domains": {"parent:333": [6, 7], "attribute:333:0": [0, 1]},
        "initial": {"global:1": 0, "parent:333": 6, "attribute:333:0": 0},
        "forms": [
            {"action": 4, "routine": 8, "templates": [{"template": "go <direct>"}]}
        ],
        "rules": [
            move,
            {"actions": [], "params": [], "effects": {"parent:333": 9}},
            {
                "actions": [],
                "params": [["direct", [3], True]],
                "guards": move["guards"],
                "effects": {"attribute:333:0": 1},
            },
            {"effects": {"global:1": 1}},
        ],
    }
    choice = {"actor": 333, "binding": [None, None, None, 3]}
    observed = {
        "alternatives": [choice],
        "observed": [[333, "parent", 7]],
        "deltas": [["parent:333", 6, 7]],
    }
    empty = {"alternatives": [choice], "observed": [], "deltas": []}
    reference = {
        "inputs": {"story": digest},
        "seeds": {
            "1": {
                "turns": [
                    {"main": observed, "fork": empty},
                    {"main": empty, "fork": empty},
                ]
            }
        },
    }
    flag = {"object": 333, "field": 0, "mask": 128, "before": 0, "after": 128}
    hand = {
        "story": list(data[2:4] + data[18:24] + data[28:30]),
        "rules": [
            {"changes": [flag], "arrival": [333, 9]},
            {"changes": [flag], "locations": [[333, 6]], "arrival": None},
            {"changes": [], "locations": [[333, 6], [333, 9]], "arrival": None},
        ],
    }
    paths = [tmp_path / name for name in ("compiled", "frozen", "hand")]
    for path, value in zip(paths, (compiled, reference, hand), strict=True):
        path.write_text(json.dumps(value), encoding="utf8")
    return list(map(str, [story, *paths]))


def test_prompt(tmp_path, capsys):
    """An unbound producer can cover an arrival without predicting the move."""
    args = _inputs(tmp_path)
    finite_audit.main(args)
    report = json.loads(capsys.readouterr().out)
    assert report["hand"]["covered"] == 3
    assert report["hand"]["reachable"] == 2
    assert report["hand"]["all_covered"] == 2
    assert report["hand"]["single_producer"] == 1
    assert report["hand"]["unbound"] == 1
    assert report["hand"]["joint_enabled"] == 1
    assert report["seeds"]["1"]["boot_hand"]["reachable"] == 3
    assert report["hand"]["location"] == {
        "required": 2,
        "covered": 1,
        "missing": [[333, 9]],
        "required_actors": [333],
        "exit_actors": [333],
    }
    assert report["seeds"]["1"]["boot_hand"]["location"]["covered"] == 2
    totals = report["seeds"]["1"]["counts"]
    assert totals["main"]["object_tp"] == 1
    assert totals["main"]["object_fp"] == 1
    assert totals["fork"]["object_fp"] == 2
    assert totals["main"]["exact"] == 0
    with pytest.raises(ValueError, match="story mismatch"):
        finite_audit.main(["target/planetfall.z3", *args[1:]])


def test_alignment():
    """A missing negative guard or inconsistent pre-state cannot pass silently."""
    assert not finite_audit.matches([["actor", [1], False]], {})
    index = finite_audit.Index({"rules": [], "forms": [], "enabled": [], "domains": {}})
    row = {"alternatives": [], "observed": [], "deltas": [["global:0", 2, 1]]}
    with pytest.raises(ValueError, match="misaligned"):
        finite_audit.audit(index, {}, [{"main": row, "fork": row}], 1)

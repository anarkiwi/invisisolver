"""Check dependency queries and call labels against story behavior."""

import json
import subprocess

import pytest

from tools import dispatch, why

SOLVER = "target/release/invisisolver"


def query(goal, *options):
    """Ask Zork I for the ways to reach a goal."""
    command = [SOLVER, "target/zork1.z3", "--ir", f"--why={goal}", *options]
    return json.loads(subprocess.check_output(command))["why"]


def test_room(capsys):
    """The trap door route needs the moved rug and the open door."""
    why.main(["target/zork1.z3", "room=Cellar"])
    lines = capsys.readouterr().out.splitlines()
    at = next(i for i, line in enumerate(lines) if "in routine 44546" in line)
    assert "global:126!=0, attribute:240:11!=0" in lines[at]
    assert lines[at + 1].strip() == "routine:44546"
    assert "go d/down from 75 (Living Room)" in lines[at + 2]


def test_deep():
    """Following the rug flag reaches the rug's handler and its commands."""
    shallow = query("room=Cellar")
    deep = query("room=Cellar", "--deep")
    assert "global:126!=0" not in shallow["graph"]
    ways = deep["graph"]["global:126!=0"]["any"]
    assert [way["pc"] for way in ways] == [44788]
    handlers = deep["graph"]["routine:44588"]["any"]
    assert [way["handler"]["object"] for way in handlers] == [55]
    text = "\n".join(why.render(deep, {"55": "carpet"}))
    assert "handler of object 55 (carpet)" in text
    assert "command=" in text


@pytest.mark.parametrize(
    "goal", ["room=Nowhere", "attribute:1:32=1", "parent:0=1", "word:1=1", "global:1"]
)
def test_invalid(goal):
    """Reject names, bits and fields that the story lacks."""
    with pytest.raises(subprocess.CalledProcessError):
        query(goal)


def test_witnesses(tmp_path):
    """Every replayed change of a field is among the ways to that value."""
    commands = tmp_path / "commands"
    commands.write_text("open mailbox\ntake leaflet\nnorth\n", encoding="utf-8")
    command = [SOLVER, "target/zork1.z3", "--ir", "--handlers", "--dispatch"]
    trace = json.loads(subprocess.check_output([*command, f"--trace={commands}"]))
    checks = trace["trace"]["checks"]
    assert not checks["mismatches"]
    assert checks["calls"] and checks["writes"]["closed"]
    events = [e for turn in trace["trace"]["turns"][1:] for e in turn["events"]]
    actions = [e["action"]["objects"] for e in events if "action" in e]
    assert [230, 0] in actions
    writes = [e["write"] for e in events if "write" in e]
    seen = 0
    for field in ("attribute:230:11", "parent:76", "global:0"):
        for row in writes:
            if row["field"] == field and row["before"] != row["after"]:
                goal = f"{field}={row['after']}"
                ways = query(goal)["graph"][goal]["any"]
                assert row["pc"] in [way.get("pc") for way in ways]
                seen += 1
    assert seen == 3


def test_labels():
    """Name bindings by their story data, omitting literal operands."""
    calls = [
        {"targets": {"100": ["literal", {"queued": {"routine": 8, "pc": 9}}]}},
        {
            "targets": {
                "100": [{"exit": {"object": 3, "number": 30}}],
                "102": [{"action": 4}, {"passed": {"routine": 8, "pc": 11}}],
            }
        },
    ]
    assert dispatch.labels(calls) == {
        100: {"callback:9", "property:3:30"},
        102: {"action:4", "passed:11"},
    }


def test_describe():
    """Render each kind of alternative from a small graph."""
    graph = {
        "goal": "global:1=2",
        "roles": {"action": [9]},
        "commands": {"5": ["wave <direct>"]},
        "tests": {"0": ["global:9!=5", "global:9=6"]},
        "graph": {
            "global:1=2": {"any": [{"initial": True}, {"pc": 7, "routine": 6,
                "condition": 0, "restores": True, "needs": ["routine:6", "global:3=1"]}]},
            "routine:6": {"any": [
                {"timer": {"pc": 12, "needs": ["routine:6"]}},
                {"command": ["wave <direct>"], "action": 5, "before": True}]},
        },
    }  # fmt: skip
    assert list(why.render(graph, {})) == [
        "global:1=2",
        "  - initial True",
        "  - restore 7 in routine 6 when tests involve "
        "command!=wave <direct>, command=action 6",
        "    global:3=1 [goal]",
        "    routine:6",
        "      - timer set at 12",
        "        routine:6 [above]",
        "      - before command 5: wave <direct>",
    ]

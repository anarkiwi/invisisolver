"""Exercise path correlation, bounded regression and concrete V3 witnesses."""

import json
from pathlib import Path
import re
import subprocess
import pytest
import z3

from tools import model, relations, symbolic


def program(functions):
    """Build a small IR model with three word fields."""
    fields = {"parent:1": {"address": 8, "width": 1, "max": 1}}
    for i in range(3):
        fields[f"global:{i}"] = {"address": 10 + 2 * i, "width": 2, "max": 65535}
    return {
        "functions": functions,
        "transitions": [],
        "fields": fields,
        "story_sha256": "demo",
    }


def routine(entry, effects, defaults=()):
    """One block with a normal return."""
    return {
        "entry": entry,
        "effects": effects,
        "defaults": defaults,
        "tests": {},
        "defs": {},
        "blocks": {str(entry): [e["pc"] for e in effects]},
        "exits": {str(entry): {"return": {"word": 1}}},
    }


def write(pc, slot, value):
    """Construct one lifted global store."""
    return {"pc": pc, "op": {"store_global": slot}, "args": [value]}


def test_paired_call():
    """Two phi nodes and a helper must not fabricate mixed argument pairs."""
    helper = routine(
        205, [write(205, 0, {"input": 0}), write(206, 1, {"input": 1})], [0, 0]
    )
    helper["exits"]["205"] = {"return": {"input": 0}}
    caller = routine(
        103,
        [
            {"op": "call", "args": [{"word": 100}, {"ref": 0}, {"ref": 1}], "pc": 130},
            write(131, 2, {"result": 130}),
        ],
        [0],
    )
    caller.update(
        blocks={"103": [103], "110": [110], "120": [120], "130": [130, 131]},
        tests={"103": {"value": {"input": 0}, "nonzero": True, "taken": {"pc": 120}}},
        exits={
            "103": {"pc": 110},
            "110": {"pc": 130},
            "120": {"pc": 130},
            "130": {"return": {"word": 1}},
        },
        defs={
            str(i): {
                "op": {"phi": [110, 120]},
                "pc": 130,
                "args": [{"word": a}, {"word": b}],
            }
            for i, (a, b) in enumerate([(3, 5), (4, 6)])
        },
    )
    data = program({"100": caller, "200": helper})
    request = {
        "actions": [{"routine": 100, "args": [None]}],
        "goal": {"global:0": 3, "global:1": 6},
    }
    assert relations.solve(data, request)["status"] == "unsat"
    request["goal"] = {"global:0": 3, "global:1": 4, "global:2": 3}
    assert relations.solve(data, request)["steps"][0]["args"] == [0]
    assert relations.solve(data, dict(request, depth=0))["status"] == "unknown"


def test_joint_steps():
    """Ordering matters when a step invalidates a previous goal."""
    first = routine(101, [write(101, 0, {"word": 1}), write(102, 1, {"word": 0})])
    second = routine(201, [write(201, 1, {"global": {"slot": 0, "at": 201}})])
    data = program({"100": first, "200": second})
    request = {
        "actions": [{"routine": 100}, {"routine": 200}],
        "before": {"global:0": 0, "global:1": 0},
        "goal": {"global:0": 1, "global:1": 1},
    }
    assert relations.solve(data, request)["status"] == "unsat"
    result = relations.solve(data, dict(request, limit=2))
    assert result["shortest"]
    assert [s["action"] for s in result["steps"]] == [0, 1]
    assert result["steps"][-1]["after"] == request["goal"]


def test_loop():
    """An unrolled loop must distinguish a coverage gap from an impossible value."""
    fn = routine(101, [write(101, 0, {"ref": 0})])
    fn.update(
        defs={
            "0": {
                "op": "add",
                "pc": 101,
                "args": [{"global": {"slot": 0, "at": 101}}, {"word": 1}],
            },
            "1": {"op": "signed_lt", "pc": 101, "args": [{"ref": 0}, {"word": 2}]},
        },
        tests={"101": {"nonzero": True, "value": {"ref": 1}, "taken": {"pc": 101}}},
    )
    data = program({"100": fn})
    req = {
        "actions": [{"routine": 100}],
        "before": {"global:0": 0},
        "goal": {"global:0": 2},
    }
    assert relations.solve(data, req)["status"] == "unknown"
    assert relations.solve(data, dict(req, unroll=1))["status"] == "sat"
    assert (
        relations.solve(data, dict(req, unroll=1, goal={"global:0": 1}))["status"]
        == "unsat"
    )


@pytest.mark.parametrize(
    "op,a,b,expected",
    [
        ("signed_div", -7, 3, -2),
        ("signed_mod", -7, 3, -1),
        ("signed_div", -32768, -1, -32768),
        ("add", 65535, 1, 0),
        ("has_bits", 5, 4, 1),
        ("signed_gt", 65535, 0, 0),
    ],
)
def test_words(op, a, b, expected):
    """Use V3 signed division and remainder with wrapping results."""
    result, checks = symbolic.calculate(
        None, None, op, [symbolic.word(a), symbolic.word(b)]
    )
    assert z3.is_true(z3.simplify(z3.And(result == expected, *checks)))


def test_unknown():
    """An unresolved call cannot establish impossibility."""
    fn = routine(103, [{"pc": 103, "op": "call", "args": [{"input": 0}]}], [0])
    data = program({"100": fn})
    req = {"actions": [{"routine": 100, "args": [None]}], "goal": {"global:0": 1}}
    result = relations.solve(data, req)
    assert result["status"] == "unknown" and result["unsupported"]
    with pytest.raises(ValueError, match="story mismatch"):
        relations.solve(data, dict(req, story_sha256="wrong"))
    with pytest.raises(ValueError, match="no transition"):
        relations.solve(data, dict(req, actions=[{"routine": 100, "through": 103}]))


def real_story(name, capsys):
    """Lift from the pinned story without trace assistance."""
    model.main([f"target/{name}.z3"])
    return json.loads(capsys.readouterr().out)


def test_mailbox(capsys, tmp_path):
    """Infer the receiver and compare the changed flag with the running VM."""
    report = real_story("zork1", capsys)
    path = tmp_path / "model.json"
    path.write_text(json.dumps(report), encoding="utf-8")
    relations.main([str(path), "tests/relations/mail.json"])
    result = json.loads(capsys.readouterr().out)
    required = result["required_at_length"]
    assert required["global:72"] == 230 and required["attribute:230:18"] == 1
    assert "property:230:10" not in required
    script = (
        "break 34919\ncontinue\ninput open mailbox\nglobal 72\n"
        "object 230\nstep\nobject 230\nquit\n"
    )
    log = subprocess.check_output(
        ["target/release/invisisolver", "target/zork1.z3", "--debug", "--frotz"],
        input=script,
        text=True,
    )
    assert f"value={required['global:72']}" in log
    flag = report["fields"]["attribute:230:11"]
    address = flag["address"] - 1
    bits = [
        int(word, 16) & flag["mask"]
        for word in re.findall(rf"0x{address:x} \[\w+, (\w+),", log)
    ]
    assert list(map(bool, bits)) == [
        bool(result["before"]["attribute:230:11"]),
        bool(result["steps"][0]["after"]["attribute:230:11"]),
    ]
    assert result["steps"][0]["after"]["attribute:230:11"] == 1


def test_pod(tmp_path, capsys):
    """Check the inferred joint precondition and both writes at the VM boundary."""
    request = json.loads(Path("tests/relations/pod.json").read_text(encoding="utf-8"))
    report = real_story("planetfall", capsys)
    answer = relations.solve(report, request)
    assert answer["required_at_length"] == {
        "global:216": 10,
        "global:0": 167,
        "parent:52": 230,
    }
    assert (
        relations.solve(
            report, dict(request, goal={"parent:214": 167, "parent:150": 168})
        )["status"]
        == "unsat"
    )
    timing = json.loads(Path("tests/relations/timing.json").read_text(encoding="utf-8"))
    plan = relations.solve(report, timing)
    assert plan["shortest"] and not plan["incomplete"]
    assert [step["after"]["global:216"] for step in plan["steps"]] == list(range(1, 12))
    assert plan["required_at_length"]["parent:52"] == 230
    prefix = tmp_path / "prefix"
    prefix.write_text(
        "wait\n" * 8 + "w\nget into webbing\n" + "wait\n" * 11, encoding="utf-8"
    )
    script = (
        "break routine 31524\nbreak 32366\ninput wait\nglobal 216\nglobal 0\n"
        "parent 52\ncontinue\nglobal 216\nparent 214\nparent 150\nquit\n"
    )
    log = subprocess.check_output(
        [
            "target/release/invisisolver",
            "target/planetfall.z3",
            "--debug",
            "--frotz",
            f"--from={prefix}",
        ],
        input=script,
        text=True,
    )
    assert re.findall(r"value=(\d+)", log) == ["10", "167", "11"]
    assert [int(x, 16) for x in re.findall(r"^0x\w+ \[(\w+)\]$", log, re.M)] == [
        230,
        167,
        167,
    ]


def test_snapshot_and_partial():
    """Capture a global before a later store and keep an unsupported alternate path open."""
    fn = routine(
        103,
        [write(103, 0, {"word": 5}), write(104, 1, {"global": {"slot": 0, "at": 103}})],
        [0],
    )
    fn["tests"] = {
        "104": {"value": {"input": 0}, "nonzero": False, "taken": {"pc": 105}}
    }
    fn["blocks"]["105"] = [105]
    fn["effects"].append({"pc": 105, "op": "input_line", "args": []})
    fn["exits"]["105"] = "stop"
    data = program({"100": fn})
    query = {
        "before": {"global:0": 42},
        "goal": {"global:1": 42},
        "actions": [{"routine": 100, "args": [None]}],
    }
    result = relations.solve(data, query)
    assert result["incomplete"] and "required_at_length" not in result
    assert result["steps"][0]["args"] != [0]
    query["actions"][0]["args"] = [1]
    query["goal"]["global:1"] = 5
    assert relations.solve(data, query)["status"] == "unsat"

"""Differential source checks against a synthetic V3 program."""

import hashlib
import json
from zipfile import ZipFile

import pytest

from tools import zil
from tools.zil_ablation import milestones

SOURCE = """
;<ROUTINE SKIP () <REMOVE ,BOX>>
<SYNTAX GO = GO>
<ROUTINE GO ()
    <SETG AGE <+ ,AGE 1>>
    <COND (<NOT <ZERO? ,AGE>> <REMOVE ,BOX>)>>
"""
ZAP = """
.OBJECT BOX,0,0,0,0,0,T?BOX
.GVAR AGE=0
.FUNCT GO
START::
 CALL RUN,TICK
.FUNCT RUN
.FUNCT TICK
"""


def story():
    """One object, one global, entry at byte 120."""
    data = bytearray(160)
    data[0] = 3
    data[7] = 121
    data[11] = 16
    data[13] = 100
    data[86] = 87
    return data


def program():
    """Model the add, conditional removal and a callback."""
    age = {"global": {"slot": 0, "at": 121}}
    return {
        "story_sha256": hashlib.sha256(story()).hexdigest(),
        "grammar": {
            "forms": [{"routine": 120, "arity": 0, "templates": [{"verb": 5}]}],
            "verbs": {"5": ["go"]},
        },
        "functions": {
            "120": {
                "defs": {
                    "1": {"op": "add", "args": [age, {"word": 1}]},
                    "2": {"op": "zero", "args": [age]},
                },
                "effects": [
                    {"op": {"store_global": 0}, "pc": 122, "args": [{"ref": 1}]},
                    {"op": "remove", "pc": 130, "args": [{"word": 1}]},
                    {"op": "call", "pc": 135, "args": [{"word": 70}, {"word": 75}]},
                ],
                "tests": {"127": {"value": {"ref": 2}}},
                "guards": {"130": [[127, False]]},
            }
        },
        "event_rules": [{"effect": 130, "update": 122}],
    }


def test_cli(tmp_path, monkeypatch, capsys):
    """Recover complete forms, follow packed callbacks and scope strict mode."""
    path = tmp_path / "test.z3"
    path.write_bytes(story())
    archive = tmp_path / "test.zip"
    with ZipFile(archive, "w") as z:
        z.writestr("demo.zil", SOURCE + '<OBJECT BROKEN (DESC "test")')
        z.writestr("demo.zap", ZAP)
    monkeypatch.setattr(zil.Cache, "resolve", lambda *_: archive)
    monkeypatch.setattr(
        zil.subprocess, "check_output", lambda args: json.dumps(program())
    )
    args = ["planetfall", "--story", str(path), "--strict"]
    assert zil.main(args) == 1
    report = json.loads(capsys.readouterr().out)
    assert report["partial_files"] == {"demo.zil": 7}
    assert report["bindings"] == {"GO": 120, "RUN": 140, "TICK": 150}
    assert report["summary"] == {"matched": 2}
    assert report["events"] == [{"effect": 130, "update": 122}]
    assert zil.main(args + ["--only", "go"]) == 0


def test_differences():
    """Guard polarity, wrong slots and aliases cannot pass by opcode alone."""
    units = {"file": zil.PARSER.parse(SOURCE)}
    ir = program()
    function = ir["functions"]["120"]
    function["guards"]["130"][0][1] = True
    function["defs"]["1"]["args"][1]["word"] = 2
    bound = zil.grammar_bindings(units, ir)
    assert bound == {"GO": 120}
    result = zil.compare(units, ir, bound, ({"AGE": 0}, {"BOX": 1}))
    assert result["summary"] == {"missing": 1, "guard_mismatch": 1}
    assert zil.compare(units, ir, bound, ({}, {}))["summary"] == {"unresolved": 2}
    assert zil.compare(units, ir, {}, ({}, {}))["summary"] == {"unbound": 2}
    assert not zil.compare(units, ir, bound, ({}, {}), "SKIP")["sites"]


def test_layout():
    """Reject conflicting links, values, call targets and ambiguous verbs."""
    data = story()
    assert zil.symbols("", data)[2]
    data[82] = 1
    assert zil.symbols(ZAP, data)[2] == "object links differ"
    data[82] = 0
    data[101] = 1
    assert zil.symbols(ZAP, data)[2] == "global initializers differ"
    with pytest.raises(ValueError, match="conflicting"):
        zil.addresses(ZAP.replace("RUN,TICK", "RUN,RUN"), data, program())
    assert zil.unique([("x", 1), ("x", 2)]) == {}


def test_branches():
    """Short circuits and successive arms impose negative dependencies."""
    forms = zil.PARSER.parse(
        "<COND (<ZERO? ,A> <REMOVE ,B>) (T <OR <IN? ,B ,C> <REMOVE ,C>>)>"
    )
    assert [[truth for _, truth in path] for _, path in zil.changes(forms)] == [
        [True],
        [False, False],
    ]
    assert zil.expression(zil.PARSER.parse("<>")[0], {}, {}) == ("word", 0)
    assert zil.lifted({"input": 1}, {}) is None


def test_prefix(tmp_path):
    """Reject divergent solutions even when story headers agree."""
    path = tmp_path / "demo.json"
    path.write_text(
        json.dumps(
            {
                "story_sha256": "abc",
                "goals": [
                    {
                        "turn": 1,
                        "id": "step",
                        "prefix_sha256": hashlib.sha256(b"get").hexdigest(),
                    }
                ],
            }
        ),
        encoding="utf-8",
    )
    ir = {"story_sha256": "abc"}
    assert milestones(path, ir, ["get", "drop"]) == {"step": 1}
    with pytest.raises(ValueError, match="prefix"):
        milestones(path, ir, ["skip"])
    with pytest.raises(ValueError, match="story"):
        milestones(path, {"story_sha256": "def"}, ["get"])

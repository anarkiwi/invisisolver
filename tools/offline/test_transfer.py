"""Synthetic collection with renamed commands, a gate, and nested cargo."""

import json
import subprocess
import sys

import pytest

from . import deposit
from .collection import Collection, recover
from .model import Program
from .test_model import _example
from .transfer import Projection
from .planning import solve


def _count_ir():
    ops = [
        {"pc": 1, "guards": [{"pc": 2, "when": True}]},
        {"pc": 2, "op": "je", "origins": [[{"result": 3}], [{"constant": 2}]]},
        {
            "pc": 3,
            "call": {"targets": [4]},
            "origins": [[{"constant": 2}], [{"constant": 7}]],
        },
        {"pc": 5, "guards": [{"pc": 6, "when": True}]},
        {
            "pc": 6,
            "op": "test_attr",
            "origins": [[{"result": 8}, {"result": 9}], [{"constant": 13}]],
        },
        {"pc": 8, "op": "get_child", "origins": [[{"variable": 1}]]},
    ]
    return {
        "routines": [{"instructions": ops}],
        "totals": {
            "counters": [
                {"variable": 17, "setters": [{"pc": 1, "expression": {"constant": 80}}]}
            ],
            "walks": [
                {"routine": 4, "sibling": 9, "reductions": [{"pc": 5, "delta": 1}]}
            ],
        },
    }


def test_count():
    """Reject an increment whose object is unrelated to the sibling chain."""
    ir = _count_ir()
    assert recover(ir, 80) == Collection(7, 13, 2, 1, 4)
    ir["totals"]["walks"][0]["sibling"] = 12
    with pytest.raises(ValueError, match="unique"):
        recover(ir, 80)


def _world():
    ir, ending = _example()
    data = ir["initial_memory"]["bytes"]
    data[65], data[71] = 20, 4
    ir["dependencies"] = {"bindings": {"19": ["actor"]}}
    ir["objects"] = []
    for index, (item, parent, name) in enumerate(
        [
            (5, 6, "gem"),
            (6, 20, "tray"),
            (7, 21, "bin"),
            (8, 0, "lever"),
            (9, 0, "coin"),
        ]
    ):
        offset = 75 + 9 * index
        data[offset + 4] = parent
        if item in {5, 9}:
            data[offset + 1] = 4
        ir["dictionary"].append({"address": 250 + index, "text": name})
        ir["objects"].append(
            {
                "id": item,
                "offset": offset,
                "name": name,
                "properties": [{"data": [0, 250 + index]}],
            }
        )
    ir["exits"] = {
        "directions": [{"number": 1, "words": ["through"]}],
        "exits": [
            {
                "object": 20,
                "to": 21,
                "reader": 10,
                "direction": 1,
                "kind": "attribute",
                "attribute": {"object": 8, "number": 2, "set": True},
            }
        ],
    }
    return ir, ending


def _links():
    plain = {"preposition": None, "search_flags": []}
    forms = {
        "1": {"verbs": ["lift"], "action": 1, "slots": [plain]},
        "2": {
            "verbs": ["stow"],
            "action": 2,
            "slots": [
                {**plain, "search_flags": ["HAVE"]},
                {"preposition": 3, "aliases": [{"text": "inside"}]},
            ],
        },
        "3": {"verbs": ["pull"], "action": 3, "slots": [plain]},
    }
    return {
        "story_sha256": "example",
        "target": None,
        "forms": forms,
        "patterns": [
            {
                "syntax": 1,
                "pc": 101,
                "change": {"parent": ["direct", "actor"]},
                "conditions": [{"global": [4, [0], True]}],
            },
            {
                "syntax": 2,
                "pc": 102,
                "change": {"parent": ["direct", "indirect"]},
                "conditions": [{"parent": ["direct", "indirect", False]}],
            },
            {
                "syntax": 3,
                "pc": 103,
                "change": {"flag": ["direct", 2, True]},
                "conditions": [
                    {"flag": ["direct", 2, False]},
                    {"equal": ["direct", [{"fixed": 8}], True]},
                ],
            },
        ],
    }


def test_horizons():
    """Both partial orders need four turns and an actual gate producer."""
    ir, _ = _world()
    links = _links()
    for missing in (False, True):
        world = Projection(ir, links, ir["initial_memory"]["bytes"])
        targets, actions = world.regress(recover(_count_ir(), 80))
        assert len(targets) == 2
        assert not solve(world.initial, targets, actions, 3)
        plan = solve(world.initial, targets, actions, 4)
        if missing:
            assert not plan
        else:
            assert {a.text for a in plan[:2]} == {"lift gem", "pull lever"}
            assert [a.text for a in plan[2:]] == ["through", "stow gem inside bin"]
        links["patterns"].pop()


def test_prompt():
    """An insufficient boot bound cannot supply an initial state."""
    ir, end = _example()
    program = Program(ir, end, 1)
    program.compile()
    with pytest.raises(ValueError, match="line prompt"):
        program.prompt_memory(0)


@pytest.mark.parametrize("passed", [False, True])
def test_verdict(tmp_path, monkeypatch, capsys, passed):
    """A satisfiable candidate needs an independent positive replay verdict."""
    ir, end = _world()
    for path, data in [("ir", ir), ("end", end)]:
        (tmp_path / path).write_text(json.dumps(data))
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "deposit",
            "ir",
            "end",
            "story",
            ".",
            "--seed",
            "1",
            "--turns",
            "4",
            "--steps",
            "10",
        ],
    )
    monkeypatch.setattr(deposit, "recover", lambda *_: recover(_count_ir(), 80))

    def invoke(args, **_):
        if args[2] == "--interactions":
            return subprocess.CompletedProcess(args, 0, json.dumps(_links()))
        oracle = json.loads(args[3].read_text())
        assert oracle["win"] == {"all": ["in=#5:#7", "set=#5,13"]}
        assert oracle["milestones"][1]["before"] == "in=#5:#4"
        assert oracle["never"] == end["never"]
        assert json.loads(args[4].read_text())["inputs"][-1] == "stow gem inside bin"
        hits = {
            m["id"]: int(m["id"].split("-")[1])
            for m in oracle["milestones"]
            if m["id"].startswith("turn-")
        }
        return subprocess.CompletedProcess(
            args,
            int(not passed),
            json.dumps({"passed": passed, "death_banners": 0, "met_at": hits}),
        )

    monkeypatch.setattr(subprocess, "run", invoke)
    if passed:
        deposit.main()
    else:
        with pytest.raises(SystemExit):
            deposit.main()
    result = json.loads(capsys.readouterr().out)
    assert result["status"] == ("verified" if passed else "rejected")


@pytest.mark.parametrize("invalid", ["direction", "step", "child", "call"])
def test_reject_unrelated_count(invalid):
    """The tested count must depend on the first argument's child list."""
    ir = _count_ir()
    ops = {i["pc"]: i for i in ir["routines"][0]["instructions"]}
    if invalid == "direction":
        ops[1]["guards"][0]["when"] = False
    elif invalid == "step":
        ir["totals"]["walks"][0]["reductions"][0]["delta"] = 2
    elif invalid == "child":
        ops[8]["origins"] = [[{"variable": 2}]]
    else:
        ops[3]["call"]["targets"].append(10)
    with pytest.raises(ValueError, match="unique"):
        recover(ir, 80)


def test_equivalent_handlers():
    """The VM can visit an object override that realizes the projected write."""
    ir, _ = _world()
    links = _links()
    links["patterns"].append(
        {
            "syntax": 3,
            "pc": 300,
            "change": {"flag": [{"fixed": 8}, 2, True]},
            "conditions": [],
        }
    )
    world = Projection(ir, links, ir["initial_memory"]["bytes"])
    targets, actions = world.regress(recover(_count_ir(), 80))
    plan = solve(world.initial, targets, actions, 4)
    check = {"milestones": [], "require": []}
    paths = deposit.trace(check, plan, actions)
    turn = next(i for i, a in enumerate(plan) if a.text == "pull lever")
    assert set(paths[turn].values()) == {103, 300}
    override = next(name for name, pc in paths[turn].items() if pc != plan[turn].pc)
    hit = {"met_at": {override: turn + 1}}
    row = list(deposit.evidence(plan, paths, hit))[turn]
    assert row["replayed_pcs"] == [paths[turn][override]]
    assert row["model_pc"] == plan[turn].pc
    assert set(check["milestones"][-1]["after"]["any"]) == set(paths[-2])

"""Test grounded producers, blocked guards and temporal placement."""

from types import SimpleNamespace

import pytest

from tools import constraints, demands, object_repair, operator_study, panel
from tools.test_demands import effect, rule as action
from tools.test_operator_study import SOLVER, STORY, walk


def rule(index, cmd, requires, *effects):
    """Bind a native command to a synthetic transition."""
    return dict(action(index, requires, *effects), cmd=cmd)


@pytest.mark.parametrize("flag", [True, False])
def test_native_recovery(tmp_path, flag):
    """A missing prerequisite changes the room's state before the goal command."""
    args = SimpleNamespace(solver=SOLVER, story=STORY, out=tmp_path)
    model = walk()
    if flag:
        model.update(
            goal="Closed.",
            rules=[
                dict(rule(0, "close mailbox", [], effect(16, 0, 230, 1, 16)), goal=True)
            ],
        )
    else:
        model.update(
            goal="Dropped.",
            rules=[
                rule(0, "open mailbox", []),
                dict(rule(1, "drop leaflet", [0], effect(44, 64, 76)), goal=True),
            ],
        )
    for r in model["rules"]:
        r["locations"] = [[44, 64]]
    goal = model["goal"]
    cmds, _, failed = operator_study.schedule(args, model, goal, 5)
    assert not cmds
    assert failed["depth"] == len(model["rules"]) - 1
    _, ir = operator_study.topology(args)
    boot = demands.initial(STORY, panel.replay_trace(SOLVER, STORY, 1, []))
    assert object_repair.recover(model, boot, [], STORY, ir)[0] is None
    fixed, report = object_repair.recover(model, boot, failed["blocked"], STORY, ir)
    assert report["grounded"] == 1
    cmds, _, _ = operator_study.schedule(args, fixed, goal, 5)
    assert cmds[-1] == model["rules"][-1]["cmd"]
    turns = panel.replay_trace(SOLVER, STORY, 1, cmds)
    assert report["producer"]["changes"][0] in list(panel.changes(turns[-2]))
    assert model["rules"][-1]["changes"][0] in list(panel.changes(turns[-1]))


def test_departure(monkeypatch):
    """An item left behind cannot be acquired after leaving its room."""
    rules = [
        rule(0, "leave", [], effect(1, 2, 44)),
        rule(1, "place", [0], effect(44, 2)),
    ]
    rules[1]["locations"] = [[44, 2]]
    missing = {"rules": rules}
    monkeypatch.setattr(object_repair.producers, "commands", lambda *_: ["get item"])
    repaired, details = object_repair.recover(
        missing, {(3, 4, 255): 1}, [[1, 3, 4, 45]], None, None
    )
    assert details["consumer"] == 1
    assert [r["requires"] for r in repaired["rules"]] == [[2], [0], []]
    assert rules[0]["requires"] == []
    monkeypatch.setattr(
        object_repair.producers, "commands", lambda *_: ["get item", "pull item"]
    )
    assert (
        object_repair.recover(missing, {(3, 4, 255): 1}, [[1, 3, 4, 45]], None, None)[0]
        is None
    )


def test_location():
    """Resolve nested containment and reject cycles and ambient moves."""
    rules = [rule(0, "get", [], effect(1, 44, 5)), rule(1, "read", [0])]
    past = constraints.Reachability(constraints.graph(rules).reverse())
    assert object_repair.location(rules, past, {}, effect(44, 1), 1) == (44, 1)
    attr = effect(0, 16, 3, 1, 16)
    assert object_repair.location(rules, past, {(3, 4, 255): 5}, attr, 1) == (44, 1)
    assert object_repair.location(rules, past, {(3, 4, 255): 3}, attr, 1) is None
    assert object_repair.location(rules, past, {}, effect(1, 2), 1) is None
    rules[1]["locations"] = []
    assert object_repair.location(rules, past, {}, attr, 1) is None


def test_ledger_arm(tmp_path, monkeypatch):
    """A producer replaces one learned operator only after replay succeeds."""
    args = SimpleNamespace(
        solver=SOLVER, story=STORY, vm=SOLVER, out=tmp_path, objects=True
    )
    model = walk()
    model.update(
        goal="Closed.",
        rules=[
            rule(0, "open mailbox", [], effect(0, 16, 230, 1, 16)),
            dict(rule(1, "close mailbox", [0], effect(16, 0, 230, 1, 16)), goal=True),
        ],
    )
    for item in model["rules"]:
        item["locations"] = [[44, 64]]

    def replay(_vm, story, seed, commands, _markers):
        turns = panel.replay_trace(SOLVER, story, seed, commands)
        return effect(16, 0, 230, 1, 16) in panel.changes(turns[-1]), ""

    monkeypatch.setattr(operator_study.repair_study, "replay", replay)
    game = operator_study.repair_study.digest(STORY)
    evaluate = operator_study.evaluator(args, game, model, {1: ("Closed.", 2)})
    assert evaluate("reference", [1, 0])["solved"]
    assert not evaluate("drop", [1, 0])["solved"]
    result = evaluate("recover", [1, 0])
    assert result["solved"] and result["diagnostics"]["stage"] == "object"
    assert result["learned"] == result["restored"] == 1
    assert not evaluate("recover", [1, 1])["solved"]

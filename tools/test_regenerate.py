"""Exercise regression on isolated downstream demands and real grammar handlers."""

import json
from pathlib import Path

import pytest

from tools import action_model, demands, erasure_study, panel, regenerate, repair_study
from tools.test_constraints import rule
from tools.test_operator_study import SOLVER, STORY, walk
from tools.test_producers import transfer


def opening(path):
    """Construct the only initial state available to recovery."""
    return demands.initial(path, panel.replay_trace(SOLVER, path, 1, []))


def test_downstream_flag():
    """Recover a toggle without a slot or predecessor link for the opener."""
    schema = action_model.compile_model(STORY, SOLVER)[1]
    consumer = dict(
        rule(0, "close mailbox", 64),
        goal=True,
        changes=[{"object": 230, "field": 1, "mask": 16, "before": 16, "after": 0}],
    )
    model = dict(walk(), rules=[consumer])
    candidate, stats = regenerate.recover(
        model, opening(STORY), "Closed.", STORY, schema
    )
    assert stats == {"guard": 1, "inserted": 1}
    close, generated = candidate["rules"]
    assert close["requires"] == [1]
    assert generated["changes"] == [dict(consumer["changes"][0], before=0, after=16)]
    actual = panel.replay_trace(SOLVER, STORY, 1, [generated["cmd"]])
    assert generated["changes"][0] in list(panel.changes(actual[1]))


def test_terminal_exchange():
    """Derive both parents, the correct actor and prerequisites without a swap slot."""
    story = Path("target/suspended.z3")
    schema = action_model.compile_model(story, SOLVER)[1]
    pickup = dict(
        rule(0, "whiz,get wire", 90),
        locations=[[144, 90]],
        changes=[transfer(11, 155, 144)],
    )
    trip = dict(
        rule(1, "whiz,go to secondary channel", 143),
        locations=[[144, 143]],
        arrival=[144, 90],
    )
    model = {"rules": [pickup, trip]}
    candidate, stats = regenerate.recover(
        model, opening(story), "in=orange cable:Whiz", story, schema
    )
    assert stats == {"guard": 1, "unlocated": 1, "terminal": 1, "inserted": 1}
    result = candidate["rules"][-1]
    assert result["cmd"] == "whiz,swap nine- cable with fourte cable"
    assert result["requires"] == [0, 1]
    assert result["changes"] == [transfer(42, 45, 144), transfer(11, 144, 45)]
    assert not list(
        regenerate.parent_goals("in=unknown:Whiz", schema["objects"], {144})
    )


def test_ledger(tmp_path, monkeypatch, capsys):
    """Remove both toggles together and each one separately from a native puzzle."""
    toggle = {"object": 230, "field": 1, "mask": 16, "before": 0, "after": 16}
    model = dict(
        walk(),
        goal="Closed.",
        rules=[
            dict(rule(0, "open mailbox", 64), changes=[toggle]),
            dict(
                rule(1, "close mailbox", 64, [0]),
                goal=True,
                changes=[dict(toggle, before=16, after=0)],
            ),
        ],
    )
    source = tmp_path / "model"
    source.write_text(json.dumps(model), encoding="utf8")
    evidence = tmp_path / "evidence"
    row = {"solved": 1, "executed": 2}
    evidence.write_text(
        json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8"
    )
    args = list(
        map(
            str,
            [tmp_path / "study", STORY, source, evidence, "--singles", "--vm", SOLVER],
        )
    )
    monkeypatch.setattr(
        repair_study,
        "replay",
        lambda _vm, _story, _seed, cmds, _markers: (len(cmds) == 2, ""),
    )
    erasure_study.main(args)
    report = json.loads(capsys.readouterr().out)["groups"]
    assert report["joint"]["wins"] == 0
    assert report["rule"]["rescued"] == 1
    assert report["rule"]["withheld"] == 2
    with pytest.raises(ValueError, match="no supported"):
        erasure_study.groups({}, False)


def test_consumer_and_visit():
    """Reconstruct acquisition before the only departure to a blocked consumer."""
    compiled = action_model.compile_model(STORY, SOLVER)
    move = rule(0, "n", 64, destination=137)
    consumer = dict(
        rule(1, "drop leaflet", 137, [0]), goal=True, changes=[transfer(76, 44, 137)]
    )
    reduced = dict(walk(), rules=[move, consumer])
    candidate, report = erasure_study.rebuild(
        reduced, opening(STORY), "done", STORY, compiled
    )
    assert report["after"] == {"components": 1, "terminal_closure": 3}
    assert candidate["rules"][0]["requires"] == [2]
    assert report["proposals"][0]["changes"] == [transfer(76, 230, 44)]
    assert report["proposals"][0]["locations"] == [[44, 64]]
    assert not reduced["rules"][0]["requires"]


def test_forced_order():
    """A sole location producer joins fragments unless the order contradicts it."""
    compiled = action_model.compile_model(STORY, SOLVER)
    boot = opening(STORY)
    model = walk()
    model["rules"][1]["requires"] = []
    result, report = erasure_study.rebuild(model, boot, model["goal"], STORY, compiled)
    assert result["rules"][1]["requires"] == [0]
    assert report["before"]["components"] > report["after"]["components"]
    model["rules"][0]["requires"] = [1]
    result, _ = erasure_study.rebuild(model, boot, model["goal"], STORY, compiled)
    assert not result["rules"][1]["requires"]

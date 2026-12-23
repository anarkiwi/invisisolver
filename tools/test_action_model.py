"""Check compiled actions and class replacement on native V3 releases."""

import json
from pathlib import Path
import pytest

from tools import action_audit, action_model, action_study, repair_study
from tools.test_operator_study import SOLVER, STORY, walk


def test_query(capsys):
    """One transfer has both a resolved guard and an unresolved branch."""
    action_model.main(
        [
            str(STORY),
            "--command",
            "take leaflet",
            "--location",
            "44",
            "64",
            "--goal",
            '[76,"parent",44]',
        ]
    )
    (row,) = json.loads(capsys.readouterr().out)
    (write,) = row["writes"]
    assert write["guards"] == [[76, 17, 1]]
    assert write["skipped_guards"] and write["path"]
    assert write["effect"] == [76, "parent", 44]
    with pytest.raises(SystemExit):
        action_model.main([str(STORY), "--goal", "[]"])


def test_routes():
    """Check addressed movement and independent first-step alternatives."""
    compiled = action_model.compile_model(Path("target/suspended.z3"), SOLVER)
    (row,) = action_model.predict(
        compiled, "poet,go to biological laboratory", [[146, 86]]
    )
    assert row["arrival"]["room"] == 84
    assert 85 in row["arrival"]["first"]
    assert row["arrival"]["duration"] > 1
    (row,) = action_model.predict(compiled, "auda,e", [[149, 148]])
    assert row["writes"][0]["effect"] == [149, "parent", 127]


def test_projection():
    """Discard poisoned payloads while retaining the location consumer."""
    model = walk()
    compiled = action_model.compile_model(STORY, SOLVER)
    expected = model["rules"][0]["changes"]
    model["rules"][0].update(changes=[], arrival=[44, 1], duration=20)
    rows = action_audit.predictions(compiled, model["rules"])
    dropped, recovered, count = action_study.variants(model, rows, {44: 64})
    assert count == 1 and not dropped["rules"][1]["requires"]
    assert recovered["rules"][0]["changes"] == expected
    assert recovered["rules"][0]["duration"] == 1
    assert recovered["rules"][1]["requires"] == [0]
    assert list(
        action_audit.facts([{"object": 5, "field": 1, "mask": 129, "after": 128}])
    ) == [(5, 15, 0), (5, 8, 1)]


def test_ledger(tmp_path, monkeypatch, capsys):
    """Use a one-step objective to exercise native regression and prompt scoring."""
    model, evidence, zil = (tmp_path / name for name in ("model", "evidence", "zil"))
    model.write_text(json.dumps(walk()), encoding="utf8")
    row = {"solved": 1, "executed": 1, "commands": ["n", "look"]}
    evidence.write_text(
        json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8"
    )
    source = {
        "summary": {},
        "bindings": {},
        "sites": [],
        "layout_issue": None,
        "story_sha256": repair_study.digest(STORY),
    }
    zil.write_text(json.dumps(source), encoding="utf8")
    args = list(
        map(str, [tmp_path / "study", STORY, model, evidence, zil, "--vm", SOLVER])
    )
    monkeypatch.setattr(
        repair_study,
        "replay",
        lambda _vm, _story, _seed, commands, _markers: (commands[0] == "n", ""),
    )
    action_study.main(args)
    counts = json.loads(capsys.readouterr().out)["audit"]["seed-1"]
    assert counts["vm_enabled_changed"] == counts["static_exact"] == 1
    zil.write_text(json.dumps(dict(source, story_sha256="bad")), encoding="utf8")
    with pytest.raises(ValueError, match="mismatch"):
        action_study.main(args)


def test_entry_redirect():
    """An exit's destination can dispatch a second actor transfer."""
    compiled = action_model.compile_model(Path("target/planetfall.z3"), SOLVER)
    rows = list(action_model.predict(compiled, "w", [[52, 82]]))
    (write,) = rows[0]["writes"]
    assert write["effect"] == [52, "parent", 146]
    assert {r["to"] for r in write["redirects"]} == {3, 237}
    assert action_audit.movement(rows) is None

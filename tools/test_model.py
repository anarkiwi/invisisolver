"""Verify guarded state models against synthetic algebra and VM traces."""

import json

import pytest

from tools import domains, model, transitions


def test_modular_closure():
    """A weighted cycle admits odd words in one slot and even in the other."""
    fields = {f"global:{i}": {"initial": x} for i, x in enumerate([1, 4, 2, 7, 42, 0])}
    fn = {
        "defs": {
            "1": {"op": "add", "args": [{"word": 3}, {"global": {"slot": 0}}]},
            "2": {"op": "sub", "args": [{"global": {"slot": 1}}, {"word": 1}]},
        }
    }
    writes = [
        {"routine": 12, "target": f"global:{i}", "value": value}
        for i, value in enumerate(
            [
                {"ref": 2},
                {"ref": 1},
                {"global": {"slot": 1}},
                {"word": 10},
                {"result": 3},
                {"global": {"slot": 4}},
            ]
        )
    ]
    domains.solve(fields, writes, {"functions": {"12": fn}})
    assert fields["global:0"]["domain"] == [{"step": 2, "residues": [1]}]
    for slot in (1, 2):
        assert fields[f"global:{slot}"]["domain"] == [{"step": 2, "residues": [0]}]
    assert fields["global:3"]["domain"] == [{"step": 65536, "residues": [7, 10]}]
    assert fields["global:5"]["domain"] == [{"step": 1, "residues": [0]}]
    fields["global:0"]["changes"] = [[1, 1, 65535], [2, 65535, 0]]
    assert list(domains.violations(fields)) == [
        {"turn": 2, "key": "global:0", "value": 0}
    ]


def test_replay(tmp_path, capsys):
    """Open, remove an item and close. Check parent and flag witnesses."""
    commands = tmp_path / "mail"
    commands.write_text("open mailbox\ntake leaflet\nclose mailbox\n", encoding="utf-8")
    model.main(["target/zork1.z3", "--trace", str(commands)])
    report = json.loads(capsys.readouterr().out)
    assert not report["stats"]["domain_violations"]
    assert report["stats"]["replay"]["mismatches"] == 0
    assert report["objects"]["76"] == "leaflet"
    assert report["fields"]["parent:76"]["changes"] == [[2, 230, 44]]
    assert "sibling:4" in report["fields"]["global:202"]["overlaps"]
    assert report["fields"]["global:202"]["domain"] == [{"step": 1, "residues": [0]}]
    assert 40173 in {
        w["pc"] for w in model.focus(report, "attribute:224:24")["transitions"]
    }
    assert 40173 not in {
        w["pc"] for w in model.focus(report, "attribute:230:24")["transitions"]
    }
    moves = model.focus(report, "parent:76")["transitions"]
    assert any(w["actions"] for w in moves)
    assert model.object_view(report, "230")["name"] == "small mailbox"
    assert any(row["op"] == "move" and row["target"] == "parent:*" for row in moves)
    assert any(
        row["op"] == "move" for row in model.focus(report, "child:4")["transitions"]
    )
    assert any(
        f.get("changes") == [[1, 0, 1], [3, 1, 0]]
        for k, f in report["fields"].items()
        if k.startswith("attribute:230:")
    )
    assert 350 in report["fields"]["global:1"]["tested"]
    assert any(row.get("to") == 64 for row in report["exits"])


def test_callbacks(capsys):
    """Recover the escape-pod event from static roots alone."""
    model.main(["target/planetfall.z3"])
    report = json.loads(capsys.readouterr().out)
    assert any(label.startswith("callback:") for label in report["dispatch"]["31524"])
    rules = [r for r in report["rules"] if r["routine"] == 31524]
    assert {r["moved"] for r in rules} == {150, 214}
    assert {r["trigger"] for r in rules} == {11}
    move = next(row for row in report["transitions"] if row["pc"] == 32360)
    assert {"global:216", "parent:52"} <= set(move["requires"])
    assert move["target"] == "parent:214"
    assert move["guards"][-1]["nonzero"]


def test_array(capsys):
    """A dynamic dial index aliases an apparent global slot."""
    model.main(["target/suspended.z3", "--field", "global:218"])
    result = json.loads(capsys.readouterr().out)
    assert "array:178:2:2" in result["storage"]["overlaps"]
    assert any(
        w["target"] == "array:178:*:2" and w["pc"] == 41982
        for w in result["transitions"]
    )


def test_counter(capsys):
    """Read modify branch operations retain their threshold and update."""
    model.main(["target/counter.z3", "--entry-only", "--field", "global:3"])
    result = json.loads(capsys.readouterr().out)
    assert result["storage"]["tested"] == [7]
    assert result["transitions"][0]["translation"] == {"from": "global:3", "delta": 1}
    with pytest.raises(SystemExit):
        model.main(["target/counter.z3", "--entry-only", "--field", "bad"])


def test_property_change():
    """Decode the full big-endian property payload."""
    turn = {
        "globals": [],
        "objects": [
            {
                "id": 4,
                "set": [],
                "cleared": [],
                "properties": [{"id": 2, "before": [1, 0], "after": [0, 5]}],
            }
        ],
    }
    assert list(model.deltas(turn)) == [("property:4:2", 256, 5)]


def test_influences():
    """Alternatives count as influences without becoming requirements."""
    test = {"nonzero": True, "taken": {"pc": 12}}
    slots = {pc: {"global": {"slot": pc, "at": pc}} for pc in (10, 11)}
    fn = {
        "defs": {},
        "guards": {},
        "blocks": {"10": [10], "11": [11], "12": [12]},
        "tests": {str(pc): {**test, "value": slots[pc]} for pc in slots},
        "control": {"11": [[10, False]], "12": [[10, True], [11, True]]},
    }
    effect = {"pc": 12, "op": "store_byte", "args": [{"word": n} for n in (1, 2, 3)]}
    row = transitions.transition(fn, effect)
    assert row["requires"] == []
    assert row["influences"] == ["global:10", "global:11"]

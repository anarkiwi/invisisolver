"""Static movement, alternative gates and prompt replay checks."""

import json
from pathlib import Path

from tools import map_audit, puzzle_ir, room_map


def test_graph_audit(tmp_path, capsys, monkeypatch):
    """The booth transfer and arrival redirect require non-direction evidence."""
    monkeypatch.setattr(map_audit.plan_study, "ENDINGS", {"planetfall": ()})
    map_audit.main([str(tmp_path)])
    report = json.loads(capsys.readouterr().out)["planetfall"]
    assert report["unmapped"] == []
    assert report["covered"] == report["pairs"] == 100
    assert report["predicted_blocked"] > 0 and not report["changed_room"]
    graph = json.loads((tmp_path / "planetfall.json").read_text(encoding="utf8"))
    by_pair = {(e["object"], e["to"]): e for e in graph["edges"]}
    assert by_pair[3, 146]["kind"] == "action"
    assert by_pair[82, 237]["via"] == 146
    assert (187, 125) in set(room_map.gates(graph, 56))
    assert "digraph rooms" in (tmp_path / "planetfall.dot").read_text(encoding="utf8")


def test_dominators():
    """A gate two steps upstream matters until a bypass exists."""
    graph = {
        "rooms": {"1": "start", "2": "hall", "3": "goal"},
        "edges": [
            {"object": 1, "to": 2, "door": 7},
            {"object": 2, "to": 3},
            {"object": 2, "to": 1},
        ],
    }
    task = {"goals": {"carry": [{"parent": [4, 5]}]}}
    fields = {"parent:4": {"initial": 3}, "parent:5": {"initial": 1}}
    assert list(puzzle_ir.gated_targets(task, fields, graph)) == [(4, 5, 7)]
    graph["edges"].append({"object": 1, "to": 3})
    assert not list(puzzle_ir.gated_targets(task, fields, graph))
    assert room_map.route(graph, 1, 3) == [[graph["edges"][-1]]]


def test_guards():
    """Unknown branch inputs cannot justify rejecting an alternative."""
    state = {"global:1": 0, "parent:2": 4}
    closed = {
        "kind": "property",
        "guards": [{"field": "global:1", "op": "zero", "values": [], "truth": False}],
    }
    alternative = {"kind": "routine", "guards": [{"pc": 123}]}
    assert map_audit.classify([closed, alternative], state) == "unknown"
    assert map_audit.holds(
        {"field": "parent:2", "op": "inside", "values": [4], "truth": True}, state
    )
    assert room_map.sources(
        [
            {"op": "eq_any", "field": "global:0", "truth": True, "values": [2, 3]},
            {"op": "eq_any", "field": "global:0", "truth": False, "values": [3]},
        ],
        {1, 2, 3},
    ) == [2]


def test_route_cli(capsys):
    """Expose the guarded storage entrance on a shortest path."""
    room_map.main([str(Path("target/planetfall.z3")), "--route", "217", "187"])
    (options,) = json.loads(capsys.readouterr().out)
    assert all(
        e["door"] == 125 and e["guards"][0]["field"] == "attribute:125:11"
        for e in options
    )

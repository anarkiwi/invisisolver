"""Exercise causal ordering and cross-seed reconstruction from a saved win."""

import json

import networkx as nx
import pytest

from tools import plan_study, solution_graph


def test_support_and_interference():
    """A competing write must stay out of the interval supporting the read."""
    actions = {
        1: {"needs": {}, "effects": {"key": 1}},
        2: {"needs": {"key": 1}, "effects": {"door": 1}},
        3: {"needs": {}, "effects": {"key": 0}},
        4: {"needs": {}, "effects": {"light": 1}},
    }
    graph = solution_graph.dependencies(actions)
    assert graph[1][2]["supports"] == ["key"]
    assert graph[2][3]["protects"] == ["key"]
    assert graph[1][3]["overwrites"] == ["key"]
    assert not nx.has_path(graph, 3, 4)
    assert solution_graph.schedule(graph) == [4, 1, 2, 3]


def test_transfer(tmp_path, capsys, monkeypatch):
    """Reconstruct a longer delivery cycle with no target-seed guide."""
    solution_graph.main(["78302"])
    learned = json.loads(capsys.readouterr().out)
    assert learned["reversed"]
    assert any(
        59 in item["readers"]
        for item in learned["custody"]["parent:12"]
        if item["writer"] == 50
    )
    learned["actions"] = dict(reversed(learned["actions"].items()))
    path = tmp_path / "learned.json"
    path.write_text(json.dumps(learned), encoding="utf8")
    monkeypatch.setattr(
        plan_study, "inputs", lambda *_: pytest.fail("unexpected guide lookup")
    )
    solution_graph.main(["78302", "--graph", str(path), "--seed", "2"])
    result = json.loads(capsys.readouterr().out)
    (cycle,) = result["cycles"]
    assert (cycle["observed"], cycle["required"]) == (2, 3)
    assert set(cycle["carried"]) == {"parent:53", "parent:83"}
    commands = result["replay"]["commands"]
    pours = [i for i, cmd in enumerate(commands) if cmd.startswith("pour ")]
    assert len(pours) == 3
    assert (
        pours[1]
        < commands.index("get in bed")
        < pours[2]
        < commands.index(cycle["before"])
    )
    assert result["replay"]["changes"]["global:117"][-1][1]

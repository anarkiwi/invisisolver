"""Check producer choice, interference and guide-free cross-story planning."""

import json
from pathlib import Path
import shutil

import networkx as nx
import pytest

from tools import finite_grammar, story_plan, task_plan
from tools.location_plan import Arc, Table


def test_resources():
    """Consuming a shared resource must follow its last reader."""
    ops = [
        ("finish", None, {"delivered", "used"}, set()),
        ("deliver", None, {"item"}, {"delivered"}, {"item"}),
        ("use", None, {"item"}, {"used"}),
        ("blocked", None, {"locked"}, {"item"}),
        ("fetch", None, {"key"}, {"item"}),
    ]
    with pytest.raises(ValueError, match="exhausted"):
        task_plan.schedule(ops, "finish")
    graph = task_plan.schedule(ops, "finish", {"key"})
    assert list(nx.topological_sort(graph)) == ["fetch", "use", "deliver", "finish"]
    assert graph["use"]["deliver"]["fields"] == ["item"]
    assert "fetch" not in task_plan.schedule(ops, "finish", {"item"})


def test_repeat():
    """Two consumptions require separate instances of the same producer."""
    ops = [
        ("win", None, {"a", "b"}, set()),
        ("fill", None, set(), {"full"}),
        ("first", None, {"full"}, {"a"}, {"full"}),
        ("second", None, {"full"}, {"b"}, {"full"}),
    ]
    graph = task_plan.schedule(ops, "win")
    assert [n.split("#")[0] for n in nx.topological_sort(graph)][::2] == [
        "fill",
        "fill",
        "win",
    ]
    table = Table([Arc(1, 1, {"deltas": {"charge": 1}})], {"charge": 0})
    path = table.solve(1, None, [("charge", [2], True)], 10)["path"]
    assert path == [0, 0]
    order = task_plan.causal_order([table.arcs[i] for i in path])
    assert order[0][1]["supports"] == ["charge"]


def test_stop():
    """A stop terminator has no successor instruction."""
    dest = {"input": 1}
    fn = {
        "effects": [
            {"op": "move", "args": [{"word": 7}, dest], "pc": 1},
            {"op": {"store_global": 0}, "args": [dest], "pc": 2},
        ],
        "blocks": {"a": [1, 2]},
        "exits": {"a": "stop"},
    }
    assert len(list(finite_grammar.motion_pairs({1: fn}, {}, {7}))) == 1


@pytest.mark.parametrize(
    "case",
    [
        (
            "zork1",
            {"parent:146": 44, "attribute:146:19": 1, "parent:217": 44},
            "attribute:99:11",
        ),
        ("zork3", {"parent:126": 35, "attribute:126:19": 1}, "parent:126"),
    ],
)
def test_story(tmp_path, monkeypatch, capsys, case):
    """Reach joint predicates from a renamed story with no final room hint."""
    game, goals, support = case
    solver = Path("target/release/invisisolver").resolve()
    story = tmp_path / "story.z3"
    shutil.copyfile(f"target/{game}.z3", story)
    monkeypatch.chdir(tmp_path)
    story_plan.main([str(story), "--goal", json.dumps(goals), "--solver", str(solver)])
    result = json.loads(capsys.readouterr().out)
    assert result["status"] == "predicates reached"
    assert result["values"] == goals
    assert result["room"] == result["steps"][-1]["target"]
    assert any(support in d.get("supports", []) for _, _, d in result["dependencies"])


def test_unfounded():
    """A cycle or a missing resource cannot support a monotone goal from boot."""
    ops = [("win", None, {"a"}, set()), ("make", None, {"b"}, {"a"})]
    with pytest.raises(ValueError, match="exhausted"):
        task_plan.schedule(ops, "win")
    ops.append(("recover", None, {"a"}, {"b"}))
    with pytest.raises(ValueError, match="cycle"):
        task_plan.schedule(ops, "win")
    assert set(task_plan.schedule(ops, "win", {"b"})) == {"make", "win"}

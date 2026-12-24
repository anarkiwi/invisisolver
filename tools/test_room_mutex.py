"""Correlated state closure, ordering and held-out travel checks."""

import json
from pathlib import Path

from tools import plan_study, room_history, room_mutex


def test_triple():
    """Pairwise support need not extend to all three facts."""
    keys = set("abc")
    model = {
        "initial": dict.fromkeys(keys, 0),
        "rules": [{"effects": {k: int(k != off) for k in keys}} for off in keys],
    }
    start, graph = room_mutex.closure(model, keys)
    goal = frozenset((k, 1) for k in keys)
    assert sorted(goal) in room_mutex.exclusions(graph)["triples"]
    assert not room_mutex.orders(start, graph, goal)


def test_reorder(tmp_path, capsys):
    """The reverse repair order must replay and earn the independent ending."""
    story, guide = plan_study.inputs(Path("target"), "planetfall")
    row = json.loads(
        plan_study.invoke(
            ["target/release/invisisolver", story, "--planetfall", guide, "1"]
        )
    )
    source = tmp_path / "commands"
    source.write_text("\n".join(row["commands"]), encoding="utf8")
    path = tmp_path / "steps"
    room_history.main([str(path), "--extract", str(source)])
    room_mutex.main(["--fixture", str(path)])
    result = json.loads(capsys.readouterr().out)
    assert set(result["local"].values()) == {"unsat"}
    assert len(result["projection"]["orders"]) == 6
    assert [["global:59", 1], ["parent:46", 241]] in result["projection"]["repairs"][
        "mutex"
    ]
    changes = result["history"]["changes"]
    assert changes["global:59"][0][0] < changes["global:55"][0][0]

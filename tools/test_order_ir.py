"""Validate causal schedules against exhaustive semantics and a synthetic plan."""

from itertools import combinations, permutations
import json
from pathlib import Path
import sys

from tools import causal_order, order_ir


def action(needs, effects, terminal=False):
    """Build an opaque one-shot transition."""
    return {"needs": needs, "effects": effects, "terminal": terminal}


def executable(order, initial, actions):
    """Forward reference semantics independent of the rank encoding."""
    state = initial.copy()
    for name in order:
        op = actions[name]
        if op["terminal"] and name != order[-1]:
            return False
        if any(state[k] != v for k, v in op["needs"].items()):
            return False
        state.update(op["effects"])
    return True


def test_producers():
    """A joint repair can use either supplier but a later loss destroys support."""
    initial = {"x": 0, "y": 0, "z": 0}
    actions = {
        "fix": action({"x": 1, "y": 2}, {"z": 1}),
        "supply": action({}, {"x": 1}),
        "other": action({}, {"x": 1}),
        "break": action({"x": 1}, {"x": 0, "y": 2}),
        "finish": action({"z": 1}, {}, True),
    }
    expected = [
        order for order in permutations(actions) if executable(order, initial, actions)
    ]
    assert len(expected) == 2
    search = causal_order.Scheduler(initial, actions)
    order = search.solve()
    assert tuple(order) in expected
    covers, count = search.forced(order)
    shared = set.intersection(*(set(combinations(o, 2)) for o in expected))
    assert count == len(shared)
    assert set(covers) == {
        ("break", "fix"),
        ("fix", "finish"),
        ("supply", "fix"),
        ("other", "fix"),
    }
    del actions["other"]
    assert causal_order.Scheduler(initial, actions).solve() is None


def test_footprint():
    """An early write hides later reads. The turn and score never become guards."""
    fields = {f"global:{n}": {"address": n * 2, "width": 2} for n in (1, 2, 4, 6)}
    turn = {
        "objects": [],
        "globals": [{"global": n, "before": 0, "after": 1} for n in (1, 2, 4, 6)],
        "accesses": {"inputs": [2, 4, 8], "writes": [12]},
    }
    second = {"objects": [], "globals": [], "accesses": {"inputs": [12], "writes": []}}
    addresses = order_ir.projection(fields, [turn], [{"global": 4}], {"global:6"})
    assert set(addresses) == {8, 9, 12, 13}
    assert order_ir.transition([turn, second], addresses)[0] == {"global:4"}
    assert list(
        order_ir.split({"guarded": [2, 5, "won"]}, {2: (1, 3), 4: (2, 3)}, False)
    ) == [{"guarded": [2, 3, "won"]}, {"guarded": [3, 5, "won"]}]


def test_compile(tmp_path, monkeypatch):
    """Generate a VM-checked alternate order from synthetic command boundaries."""
    dest = tmp_path / "study"
    monkeypatch.setattr(
        sys, "argv", ["order_ir", str(dest), "--relax", "--target", str(tmp_path)]
    )
    monkeypatch.setattr(order_ir.plan_study, "ENDINGS", {"suspended": ("done",)})
    (tmp_path / "suspended.z3").write_bytes(b"story")
    plan = {
        "main": [{"retry": [2, [{"call": "work"}], []]}],
        "work": [{"route": [0, 3]}, {"require": ["won", "missed"]}],
    }
    row = {
        "commands": ["a", "b", "end"],
        "guide_steps": [(i, i, 1, 1) for i in range(3)],
        "game": "suspended",
        "solved": True,
    }

    def invoke(cmd, stdin=None):
        if stdin:
            return "done"
        if "--show-plan" in cmd:
            return json.dumps(plan)
        if str(cmd[-1]).startswith("--plan="):
            work = json.loads(Path(cmd[-1].split("=", 1)[1]).read_bytes())["work"]
            labels = [op["mark"] for op in work if "mark" in op]
            row["milestones"] = list(zip(labels, [0, 1, 1, 2, 2, 3]))
        return json.dumps(row)

    monkeypatch.setattr(order_ir.plan_study, "invoke", invoke)
    monkeypatch.setattr(
        order_ir.world,
        "inventory",
        lambda _: {"global:0": {"initial": 0, "address": 8, "width": 2}},
    )
    turns = [
        {
            "objects": [],
            "globals": [{"global": 0, "before": i, "after": i + 1}],
            "accesses": {"inputs": [8], "writes": [8]},
        }
        for i in range(4)
    ]
    monkeypatch.setattr(
        order_ir.panel,
        "trace_report",
        lambda *_: {"turns": turns, "timer_candidates": []},
    )
    order_ir.main()
    report = json.loads((dest / "audit.json").read_bytes())["games"]["suspended"][
        "work"
    ]
    assert report["parents"]["forced"] == 2
    assert report["full"]["forced"] == 3
    assert report["moved"] == 0
    assert json.loads((dest / "suspended.json").read_bytes())["work"][:2] == [
        {"route": [1, 2]},
        {"route": [0, 1]},
    ]

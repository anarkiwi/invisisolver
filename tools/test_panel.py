"""Verify goal slices against release binaries and independent state mutations."""

import json
from pathlib import Path
from types import SimpleNamespace

import networkx as nx
import pytest

from tools import endings, panel, repair_study, suspended, routes
from tools.world import inventory

SOLVER = Path("target/release/invisisolver")


def training(tmp_path, game):
    """Lift static handlers without providing a completed walkthrough."""
    story = Path(f"target/{game}.z3")
    prefix = tmp_path / "prefix"
    prefix.write_text("look\n", encoding="utf8")
    return story, panel.lift(SOLVER, story, prefix)


def test_planetfall(tmp_path):
    """Derive the lift delay and require each of the three repair flags."""
    story, ir = training(tmp_path, "planetfall")
    fields = inventory(story.read_bytes())
    state = {
        "parent:52": 113,
        "global:174": 0,
        "global:55": 1,
        "global:59": 1,
        "global:117": 1,
    }
    assert endings.suffix(ir, fields, state) == [
        "push button",
        "wait",
        "wait",
        "wait",
        "f",
    ]
    for slot in (55, 59, 117):
        with pytest.raises(ValueError, match="unrepaired"):
            endings.suffix(ir, fields, {**state, f"global:{slot}": 0})
    assert not endings.boundary(
        endings.PLANET, {"parent:52": 113, **{f"global:{k}": 0 for k in (55, 59, 117)}}
    )


def test_zork(tmp_path, monkeypatch):
    """A synthetic unlocked starting room isolates routing from score acquisition."""
    story, ir = training(tmp_path, "zork1")
    with pytest.raises(ValueError, match="boundary"):
        panel.compile_model(ir, story.read_bytes())
    ir["trace"]["turns"][1]["globals"].append({"global": 107, "before": 0, "after": 1})
    monkeypatch.setattr(panel, "lift", lambda *_: ir)
    control = tmp_path / "control"
    control.write_text("look\nsw\nin\n", encoding="utf8")
    args = SimpleNamespace(
        model=tmp_path / "prefix",
        control=control,
        story=story,
        solver=SOLVER,
        out=tmp_path,
        vm=None,
    )
    models = repair_study.endings(args)
    assert models["recover"]["diagnostics"]["ending"] == ["in", "w"]
    assert repair_study.single_player(args, models, "drop", 1)["solved"] == 0
    monkeypatch.setattr(
        panel, "solve", lambda *_: {"commands": ["look", "in", "w"], "trials": 4}
    )
    monkeypatch.setattr(repair_study, "replay", lambda *_: (False, "locked"))
    result = repair_study.single_player(args, models, "recover", 1)
    assert result["length"] is None and result["executed"] == 4
    assert result["learned"] == 1 and result["restored"] == 2


def test_dependencies():
    """Parallel pickups must precede departure and respect conflicting writes."""

    def local(name, num):
        return panel.action(name, [[1, 5]], [{"object": num}])

    rules = panel.order(
        [local("take", 2), local("open", 3), local("drop", 2), local("go", 1)]
    )
    assert [r["cmd"] for r in rules] == ["drop", "go", "open", "take"]
    assert [r["requires"] for r in rules] == [[3], [0, 2], [], []]


def exchange_rules():
    """Supply transport actions and two distinct exchange targets."""

    def pickup(obj, actor):
        return {"object": obj, "field": 4, "after": actor}

    rules = []
    for obj, actor, room, old, socket in [(59, 152, 88, 51, 50), (11, 144, 90, 42, 45)]:
        index = len(rules)
        rules.extend(
            [
                panel.action("travel", [], []),
                panel.action("pickup", [], [pickup(obj, actor)]),
                panel.action("withheld", [], [pickup(obj, socket), pickup(old, actor)]),
            ]
        )
        rules[index]["arrival"] = [actor, room]
        rules[index + 1]["requires"] = [index]
        rules[index + 2]["changes"][0]["before"] = actor
        rules[index + 2]["changes"][1]["before"] = socket
    rules.extend(
        [
            panel.action("fuse", [], [pickup(10, 13)]),
            panel.action("camera", [], [pickup(52, 146)]),
        ]
    )
    for index, r in enumerate(rules):
        r["id"] = index
        r.setdefault("requires", [])
    return rules


def test_exchange(tmp_path):
    """Recover both cable swaps from pickup and travel producers alone."""
    rules = exchange_rules()
    path = tmp_path / "rules"
    path.write_text(json.dumps(suspended.prune({"rules": rules})), encoding="utf8")
    args = SimpleNamespace(
        solver=SOLVER, story=Path("target/suspended.z3"), model=path, joint=True
    )
    arms = repair_study.prepare(args)
    missing = repair_study.evaluate(args, arms, "drop", 1)
    assert len(missing["diagnostics"]["missing"]) == 2
    model, sites, _ = arms["recover"]
    assert not any(r["cmd"] == "withheld" for r in model["rules"])
    assert {s["pc"] for s in sites} == {43619, 43627}
    for site in sites:
        r = site["rule"]
        assert {1, 3} <= set(r["requires"])
        assert "swap" in r["cmd"]
        assert sorted(e["after"] for e in r["changes"]) == sorted(
            e["before"] for e in r["changes"]
        )


def test_cli(tmp_path, monkeypatch, capsys):
    """Exercise both CLI phases with a real starting move and a tiny terminal model."""
    story, ir = training(tmp_path, "zork1")
    ir["trace"]["turns"][1]["globals"].append({"global": 107, "before": 0, "after": 1})
    monkeypatch.setattr(panel, "lift", lambda *_: ir)
    fixture = tmp_path / "model"
    panel.main([str(story), str(fixture), "--train", str(tmp_path / "prefix")])
    assert json.loads(capsys.readouterr().out)["prefix"] == 1
    model = json.loads(fixture.read_text(encoding="utf8"))
    model.update(
        goal="North of House", rules=panel.order([panel.action("n", [], [], True)])
    )
    fixture.write_text(json.dumps(model), encoding="utf8")
    panel.main([str(story), str(fixture)])
    assert json.loads(capsys.readouterr().out)["commands"] == ["n"]


def test_study_cli(tmp_path, monkeypatch, capsys):
    """A terminal marker alone cannot pass independent replay verification."""
    story, ir = training(tmp_path, "zork1")
    ir["trace"]["turns"][1]["globals"].append({"global": 107, "before": 0, "after": 1})
    monkeypatch.setattr(panel, "lift", lambda *_: ir)
    monkeypatch.setattr(panel, "solve", lambda *_: {"commands": ["look"], "trials": 1})
    control = tmp_path / "control"
    control.write_text("look\nsw\nw\n", encoding="utf8")
    vm = tmp_path / "interpreter"
    vm.write_text("#!/bin/sh\necho 'Inside the Barrow'\n", encoding="utf8")
    vm.chmod(0o700)
    repair_study.main(
        list(
            map(
                str,
                [
                    tmp_path / "study",
                    "--story",
                    story,
                    "--model",
                    tmp_path / "prefix",
                    "--control",
                    control,
                    "--vm",
                    vm,
                ],
            )
        )
    )
    result = json.loads(capsys.readouterr().out)
    assert result["measurements"]["recover"]["seed-1"]["solved"] == [0, 0]


def test_attribute_effects():
    """Convert big-endian Z-machine bits to masked object byte deltas."""
    turn = {
        "globals": [],
        "objects": [{"id": 10, "set": [9], "cleared": [31], "properties": []}],
    }
    effects = list(panel.changes(turn))
    assert [(e["field"], e["before"], e["after"]) for e in effects] == [
        (3, 1, 0),
        (1, 0, 64),
    ]


def test_waypoint_compilation():
    """Discard transit prompts but preserve first visits and a timed detour."""

    graph = nx.DiGraph()
    for a, b in [(1, 4), (1, 2), (2, 3), (3, 4)]:
        graph.add_edge(a, b, cmd="east")
    moves = []
    routes.append_move(moves, 1, 2, {"objects": []})
    routes.append_move(moves, 2, 3, {"objects": [{"id": 3, "set": [18]}]})
    routes.append_move(moves, 3, 4, {"objects": []})
    assert [m["duration"] for m in moves] == [2, 1]
    assert [m["to"] for m in routes.route(graph, 1, 4, 3)] == [2, 3, 4]
    assert [r["locations"] for r in panel.expand(moves, 7, graph)] == [
        [[7, 1]],
        [[7, 2]],
        [[7, 3]],
    ]
    with pytest.raises(ValueError, match="no route"):
        list(routes.route(graph, 1, 4, 2))


def test_trace_identity(monkeypatch):
    """Do not join an operator with a different prompt at the same index."""
    story = Path("target/planetfall.z3")
    report = {
        "story_sha256": endings.PLANET,
        "trace": {
            "seed": 1,
            "checks": {"mismatches": []},
            "turns": [{}, {"command": "look"}],
        },
    }
    monkeypatch.setattr(
        panel.subprocess, "check_output", lambda *_args, **_kw: json.dumps(report)
    )
    with pytest.raises(ValueError, match="prompt trace"):
        panel.replay_trace(SOLVER, story, 1, ["wait"])

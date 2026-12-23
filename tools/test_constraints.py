"""Recover only necessary location edges and test ordering interventions."""

from itertools import combinations
import json
from pathlib import Path

import networkx as nx
import pytest

from tools import constraints, constraint_study, interventions, panel


def rule(index, command, room, requires=(), destination=None):
    """A single travel or inventory action at an actor's current location."""
    changes = (
        []
        if destination is None
        else [
            {
                "object": 44,
                "field": 4,
                "mask": 255,
                "before": room,
                "after": destination,
            }
        ]
    )
    return dict(
        panel.action(command, [[44, room]], changes), id=index, requires=list(requires)
    )


def test_round_trip():
    """Restore an arrival edge and remove a redundant direct dependency."""
    travel = rule(0, "go", 1)
    travel["arrival"] = [44, 2]
    full = {"rules": [travel, rule(1, "take", 2, [0]), rule(2, "use", 2, [0, 1])]}
    initial = {44: 1}
    stripped, reasons = constraints.ablate(full, initial)
    assert reasons == {(0, 1): [(44, 2)], (0, 2): [(44, 2)]}
    assert [r["requires"] for r in stripped["rules"]] == [[], [], [1]]
    restored = constraints.recover(stripped, initial)
    assert [r["requires"] for r in restored["rules"]] == [[], [0], [1]]
    assert full["rules"][2]["requires"] == [0, 1]


def test_ambiguous():
    """Exclude a boot fact or a choice between independent producers."""
    rules = [
        rule(0, "move", 1, destination=2),
        rule(1, "move", 1, destination=2),
        rule(2, "inspect", 2),
    ]
    assert not constraints.infer(rules, {44: 1})
    assert not constraints.infer(rules[:1] + rules[2:], {44: 2})
    with pytest.raises(ValueError, match="partial order"):
        constraints.ablate({"rules": rules[:1] + rules[2:]}, {44: 1})


def test_intervention():
    """A fork requires moving the second successor before the producer."""
    rules = [
        rule(0, "read", 1),
        rule(1, "take", 1, [0]),
        rule(2, "open", 1, [0]),
        rule(3, "go", 1, [1, 2], 2),
    ]
    model = {"rules": rules}
    commands = [r["cmd"] for r in rules]
    rows = interventions.probe(
        model, commands, lambda trial: trial == ["open", "read", "take", "go"]
    )
    assert {(r["to"], r["won"]) for r in rows} == {(1, False), (2, True)}
    relaxed = constraints.relax(model, [(0, 2)])
    order = constraints.graph(relaxed["rules"])
    assert set(nx.transitive_closure_dag(order).edges) == {
        (0, 1),
        (1, 3),
        (0, 3),
        (2, 3),
    }
    with pytest.raises(ValueError, match="cover"):
        constraints.relax(model, [(0, 3)])


def test_cli(tmp_path, monkeypatch, capsys):
    """Real serialised rules, native solver and ledger on a one-room walk."""
    story = Path("target/zork1.z3")
    solver = Path("target/release/invisisolver")
    assert constraints.boot(solver, story, 1)[44] == 64
    data = story.read_bytes()
    move = rule(0, "n", 64, destination=137)
    look = rule(1, "look", 137, [0])
    look["goal"] = True
    model = {
        "story": list(data[2:4] + data[18:24] + data[28:30]),
        "seed": 1,
        "goal": "North of House",
        "rules": [move, look],
    }
    fixture = tmp_path / "rules.json"
    fixture.write_text(json.dumps(model), encoding="utf8")
    monkeypatch.setattr(
        constraint_study.repair_study,
        "replay",
        lambda _vm, _story, _seed, cmds, *_markers: (cmds == ["n"], ""),
    )
    constraint_study.main(
        [str(tmp_path / "study"), str(story), str(fixture), "--vm", str(solver)]
    )
    result = json.loads(capsys.readouterr().out)
    assert result["measurements"]["recover"]["seed-1"]["edges"] == [1, 0]
    assert result["measurements"]["drop"]["seed-1"]["solved"] == [1, 0]
    assert result["repairs"]["recover"]["restored"] == ["seed-1"]


def test_probes_use_seed_one(tmp_path, monkeypatch, capsys):
    """Individual successful reversals leave the independent control unchanged."""
    model = {"rules": [rule(0, "read", 1), rule(1, "take", 1, [0])]}
    fixture = tmp_path / "rules"
    fixture.write_text(json.dumps(model), encoding="utf8")
    evidence = tmp_path / "evidence"
    evidence.write_text(
        json.dumps(
            {
                "native": {
                    "after": {"seed-1": {"solved": 1, "commands": ["read", "take"]}}
                }
            }
        ),
        encoding="utf8",
    )
    output = tmp_path / "relaxed"
    seen = []

    def replay(_vm, _story, seed, commands, _markers):
        seen.append((seed, commands))
        return True, ""

    monkeypatch.setattr(interventions.repair_study, "replay", replay)
    monkeypatch.setattr(interventions, "matches", lambda *_: True)
    interventions.main(["target/zork1.z3", str(fixture), str(evidence), str(output)])
    assert seen == [(1, ["read", "take"]), (1, ["take", "read"])]
    assert json.loads(capsys.readouterr().out)[0]["won"]
    assert json.loads(output.read_bytes())["rules"][1]["requires"] == []
    assert json.loads(fixture.read_bytes())["rules"][1]["requires"] == [0]


def test_replayed_location():
    """An unrelated wait cannot satisfy a movement effect."""
    story = Path("target/zork1.z3")
    expected = [(0, rule(0, "n", 64, destination=137)["changes"])]
    assert interventions.matches(story, ["n"], expected)
    assert not interventions.matches(story, ["wait"], expected)


def test_cover_subsets():
    """Adjacent deletions preserve all indirect pairs with nonconsecutive IDs."""
    rules = [
        rule(42, "down", 1, [8, 3]),
        rule(3, "up", 1, [12]),
        rule(12, "read", 1),
        rule(8, "open", 1, [3]),
        rule(4, "take", 1, [3]),
        rule(6, "look", 1),
        rule(5, "close", 1, [42, 4]),
    ]
    order = constraints.graph(rules)
    closure = set(nx.transitive_closure_dag(order).edges)
    covers = nx.transitive_reduction(order).edges
    assert constraints.ordered_pairs(order) == len(closure)
    for size in range(len(covers) + 1):
        for removed in combinations(covers, size):
            relaxed = constraints.relax({"rules": rules}, iter(removed))
            actual = constraints.graph(relaxed["rules"])
            assert actual.nodes == order.nodes
            assert set(nx.transitive_closure_dag(actual).edges) == closure.difference(
                removed
            )
            assert actual.edges == nx.transitive_reduction(actual).edges


def test_repeated_commands():
    """A unique final command requires one of two earlier identical actions."""
    rules = [
        rule(9, "take", 1),
        rule(2, "take", 1),
        rule(7, "open", 1, [2]),
        rule(1, "look", 1, [7]),
    ]
    commands = ["take", "open", "look"]
    turns = constraints.positions(rules, commands)
    assert turns == {2: 0, 7: 1, 1: 2}
    assert set(constraints.reversals(rules, commands, turns)) == {
        (0, 1, 2, 7),
        (1, 2, 7, 1),
    }
    assert not list(constraints.reversals(rules, commands, {}))
    assert constraints.positions(rules, commands + ["take"]) == {**turns, 9: 3}
    assert not constraints.positions(rules, ["take"])


def test_conflicting_location():
    """A guard cannot imply an ordering opposite to an explicit prerequisite."""
    rules = [rule(1, "go", 1, [2], 2), rule(2, "open", 2)]
    with pytest.raises(ValueError, match="partial order"):
        constraints.ablate({"rules": rules}, {44: 1})

"""Validate inventory restoration and indexed puzzle geometry."""

from types import SimpleNamespace

from tools import story_equipment, story_equipment_grid, story_equipment_corridor


def test_grid():
    """A movable object covers the pickup cell and must reach a guarded exit."""
    grid = story_equipment_grid.Grid((0, 0, 0, 0, 0, 9, 0, 0, 0, 0), 3, 1, 2, 9, 5)
    moves = grid.plan(20)
    assert moves == [(8, 5)]
    assert not grid.adjacent(3, 1)
    assert not grid.adjacent(4, -1)
    commands = list(
        grid.expand(
            moves, {1: "r", -1: "l", 3: "d", -3: "u"}, {-3: "push north"}, ["take"]
        )
    )
    assert commands[commands.index("take") - 1] == "push north"
    grid.goal = 8
    assert grid.plan(20) == [(2, 5)]
    grid.cells = (0, 0, 1, 0, 0, 9, 0, 0, 0, 0)
    assert grid.plan(20) is None


def test_cache(monkeypatch):
    """The cache must be reachable between acquisition and involuntary loss."""
    compiler = SimpleNamespace(initial={"global:0": 25}, actor="parent:5", player=5)
    turns = [
        [("parent:3", 25, 5)],
        [("global:0", 25, 19), ("parent:5", 25, 19)],
        [("global:0", 19, 10), ("parent:3", 5, 0), ("parent:5", 19, 10)],
    ]
    monkeypatch.setattr(story_equipment.model, "deltas", lambda turn: turn)
    assert list(story_equipment.protection(compiler, turns, 10)) == [
        ("parent:3", 19, 1)
    ]
    assert not list(story_equipment.protection(compiler, turns, 19))


def test_modular_control():
    """Only positions on the control's orbit are reachable."""
    for cycle in (7, 12):
        for step in range(-cycle, cycle):
            reachable = {(step * i) % cycle: i for i in reversed(range(cycle))}
            for distance in range(-cycle, cycle):
                assert story_equipment_corridor.turns(
                    step, distance, cycle
                ) == reachable.get(distance % cycle)

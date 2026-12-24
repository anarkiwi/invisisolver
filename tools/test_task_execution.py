"""Exercise shared scheduling, live custody and branch restoration."""

from types import SimpleNamespace

import pytest

from tools import task_plan


def test_ready():
    """Let a second actor work before waiting for the first arrival."""
    graph = task_plan.schedule(
        [
            ("finish", None, {"delivered", "open"}, set()),
            ("fetch", None, set(), {"package"}),
            ("unlock", None, set(), {"open"}),
            ("deliver", None, {"package"}, {"delivered"}),
        ],
        "finish",
    )
    commands = []
    run = SimpleNamespace(commands=commands, idle=lambda: commands.append("tick"))

    def step(name, _operation):
        if name == "fetch" and "tick" not in commands:
            if "depart" in commands:
                return None
            commands.append("depart")
            return False
        commands.append(name)
        return True

    history = task_plan.execute(graph, run, step)
    assert commands == ["depart", "unlock", "tick", "fetch", "deliver", "finish"]
    assert history[0] == ["unlock", 2]
    assert history[1] == ["fetch", 4]
    del run.idle
    with pytest.raises(ValueError, match="no runnable"):
        task_plan.execute(graph, run, lambda *_: None)


def test_custody():
    """A fact held initially can disappear while acquiring another object."""
    contents = {1: 9}
    run = SimpleNamespace(commands=[], parent=contents.get)

    def fetch(_):
        pytest.fail("already held")

    def exchange(_):
        contents.clear()
        contents[2] = 9

    def finish(_):
        pytest.fail("missing first item")

    with pytest.raises(ValueError, match="missing inventory"):
        task_plan.collect(
            run, {fetch: (set(), {1}), exchange: (set(), {2})}, (finish, {1, 2}), 9
        )


def test_rollback():
    """Restore both state and inputs before advancing the safe prefix."""
    commands = ["start"]
    run = SimpleNamespace(commands=commands, position=1)

    def restore(_name, checkpoint):
        run.position, count = checkpoint
        del commands[count:]

    run.save = lambda _name: (run.position, len(commands))
    run.restore = restore

    def enter(game):
        if "wait" not in commands:
            game.position = 0
            commands.append("lost")
            return False
        assert game.position == 1
        commands.append("enter")
        return True

    with pytest.raises(ValueError, match="no progress"):
        task_plan.retry(run, enter, lambda _: None)
    task_plan.retry(run, enter, lambda _: commands.append("wait"))
    assert commands == ["start", "wait", "enter"]


def test_staging():
    """Recheck the intermediate holder before consuming a staged tool."""
    contents = {}
    run = SimpleNamespace(commands=[], parent=contents.get)

    def stage(_):
        contents[2] = 7

    def disturb(_):
        contents[2] = 8

    def finish(_):
        pytest.fail("tool moved")

    with pytest.raises(ValueError, match="missing inventory.*finish"):
        task_plan.collect(
            run,
            {stage: (set(), {(2, 7)}), disturb: ({(2, 7)}, {"ready"})},
            (finish, {(2, 7), "ready"}),
            9,
        )

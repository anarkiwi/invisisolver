"""Compare isolated prompt probes to independent command-prefix replays."""

from pathlib import Path

import pytest

from tools import fidelity_forks, panel

SOLVER = Path("target/release/invisisolver")
STORY = Path("target/planetfall.z3")


def test_isolation():
    """Match a pickup, repeated item availability and an autonomous callback."""
    commands = ["wait"] * 8 + ["in", "get into webbing", "wait"]
    alternates = ["get card", "get card"] + ["wait"] * 7 + ["look", "out"]
    main, rows = fidelity_forks.paired(SOLVER, STORY, 3, commands, alternates)
    assert main == panel.replay_trace(SOLVER, STORY, 3, commands)
    for i, row in enumerate(rows):
        witness = panel.replay_trace(SOLVER, STORY, 3, commands[:i] + [alternates[i]])
        assert row == dict(witness[-1], prompt=True)


def test_terminal():
    """Retain the final non-prompt outcome and reject misaligned probes."""
    commands = ["wait"] * 8
    story = Path("target/counter.z3")
    rows = fidelity_forks.forks(SOLVER, story, 1, commands, commands)
    assert [row["prompt"] for row in rows] == [True] * 7 + [False]
    for invalid in ([], [""] * 8, ["wait\nwait"] * 8):
        with pytest.raises(ValueError, match="fork command"):
            fidelity_forks.forks(SOLVER, story, 1, commands, invalid)

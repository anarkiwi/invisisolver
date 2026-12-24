"""Exercise story-only execution and verify the resulting command histories."""

import json
from pathlib import Path
import shutil

import networkx as nx
import pytest

from tools import blind_game, plan_study, room_history


def test_shared_requirements():
    """Two consumers must use the same producer even with scrambled declarations."""
    graph = blind_game.objectives(
        [
            ("victory", None, {"a", "b"}, set()),
            ("left", None, {"key"}, {"a"}),
            ("unused", None, set(), {"extra"}),
            ("right", None, {"key"}, {"b"}),
            ("start", None, set(), {"key"}),
        ]
    )
    assert list(nx.topological_generations(graph)) == [
        ["start"],
        ["left", "right"],
        ["victory"],
    ]
    assert graph["start"]["right"]["fields"] == ["key"]


@pytest.mark.parametrize("seed", [1, 2])
def test_story_only(tmp_path, monkeypatch, capsys, seed):
    """Only the story is present in the input directory at cold start."""
    args = room_history.parser_for(__doc__).parse_args([])
    solver = args.solver.resolve()
    story = tmp_path / "planetfall.z3"
    shutil.copyfile(args.target / story.name, story)
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        plan_study, "inputs", lambda *_: pytest.fail("unexpected guide request")
    )
    blind_game.main(
        [
            "78302",
            "--solver",
            str(solver),
            "--target",
            str(tmp_path),
            "--seed",
            str(seed),
        ]
    )
    result = json.loads(capsys.readouterr().out)
    assert list(Path.cwd().iterdir()) == [story]
    assert result["seed"] == seed
    assert all(
        result["changes"][k][-1][1] for k in ("global:55", "global:59", "global:117")
    )
    commands = result["commands"]
    assert sum(cmd.startswith("pour ") for cmd in commands) == seed + 1
    assert commands[-1] == "f"
    assert result["objectives"][-1] == ["victory", len(commands)]

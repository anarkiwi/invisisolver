"""Exercise the native budget runner against a hidden-clock story."""

import json
from pathlib import Path

import pytest

from tools import budget_run, panel, world


def test_search(tmp_path, monkeypatch):
    """A timed win needs every intermediate tick and a replay of the last input."""
    monkeypatch.setattr(budget_run, "GAMES", ("counter",))
    solver = Path("target/release/invisisolver")
    story = Path("target/counter.z3")
    last = panel.replay_trace(solver, story, 1, ["tick"] * 8)[-1]
    model = {
        "story_sha256": budget_run.digest(story),
        "pc": last["counters"][0]["tests"][0]["next_pc"],
        "goal": {"ticks": 7},
        "fields": {"ticks": world.inventory(story.read_bytes())["global:3"]},
        "rules": [
            {"guards": [["ticks", [7], False]], "effects": {}, "deltas": {"ticks": 1}}
        ],
        "commands": [
            {"text": text, "rules": [0], "objects": []} for text in ["tick", "tock"]
        ],
    }
    source = tmp_path / "counter.json"
    source.write_text(json.dumps(model))
    study = tmp_path / "experiment"
    args = [str(study), str(tmp_path), "--seconds", "2"]
    budget_run.main(args)
    for arm in budget_run.ARMS:
        path = study / arm / source.name
        result = json.loads(path.read_bytes())
        assert result["commands"] == ["tick"] * 8 and result["win"]
        assert result["duplicates"] == 7 and result["matched"] == 7
        assert result["max_joins"] == int(arm == "bidirectional")
    budget_run.main(args)
    source.write_text("{}")
    with pytest.raises(ValueError, match="changed search inputs"):
        budget_run.main(args)

"""Verify reconstruction from a stripped private fixture."""

import json
from pathlib import Path

import pytest

from tools import plan_study, room_history


def test_history(tmp_path, capsys):
    """Independently replay a full win after deleting the reference commands."""
    target = Path("target")
    story, guide = plan_study.inputs(target, "planetfall")
    ref = json.loads(
        plan_study.invoke(
            [target / "release/invisisolver", story, "--planetfall", guide, "1"]
        )
    )
    commands = tmp_path / "source"
    commands.write_text("\n".join(ref["commands"]), encoding="utf8")
    path = tmp_path / "interactions.json"
    room_history.main([str(path), "--extract", str(commands)])
    commands.unlink()
    steps = json.loads(path.read_text(encoding="utf8"))
    assert all(cmd not in room_history.COMPASS | {"wait"} for _, cmd, _ in steps)
    assert all(room != 113 for room, _, _ in steps)
    (tmp_path / story.name).write_bytes(story.read_bytes())
    room_history.main([str(path), "--target", str(tmp_path)])
    result = json.loads(capsys.readouterr().out)
    assert len(result["commands"]) < len(ref["commands"])
    assert result["rejected"]
    changes = result["changes"]
    assert [v for _, v in changes["attribute:119:11"]] == [1, 0, 1]
    opening = changes["attribute:119:11"][0][0]
    assert result["commands"][opening - 1] == "fire laser at speck"
    assert all(changes[f"global:{n}"][-1][0] < opening for n in (55, 59, 117))


def test_no_event():
    """An unexplained delay cannot silently survive as a fixed count."""
    with pytest.raises(ValueError, match="no event"):
        room_history.event([])

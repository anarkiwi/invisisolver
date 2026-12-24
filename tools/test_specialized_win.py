"""Run full-game planners with no guide or model in the input directory."""

import json
from pathlib import Path
import shutil

import pytest

from tools import plan_study, specialized_win


@pytest.mark.parametrize("game", ["zork1", "zork3", "suspended", "planetfall"])
@pytest.mark.parametrize("seed", [1, 2])
def test_win(tmp_path, monkeypatch, capsys, game, seed):
    """A renamed story must yield a maximum-result dfrotz witness."""
    solver = Path("target/release/invisisolver").resolve()
    story = tmp_path / "input.z3"
    shutil.copyfile(f"target/{game}.z3", story)
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(plan_study, "inputs", lambda *_: pytest.fail("guide input"))
    specialized_win.main([str(story), "--solver", str(solver), "--seed", str(seed)])
    result = json.loads(capsys.readouterr().out)
    assert result["game"] == game
    assert result["seed"] == seed
    assert result["commands"]
    assert result["solved"]
    assert (
        result["goal"]["pc"]
        == {"planetfall": 78302, "zork1": 43093, "zork3": 53015, "suspended": 48140}[
            game
        ]
    )
    history = dict(result["objectives"])
    assert list(history.values()) == sorted(history.values())
    assert result["objectives"][-1][1] == len(result["commands"])
    assert result["dependencies"]
    for source, target, data in result["dependencies"]:
        assert history[source] <= history[target]
        assert data["fields"]
    assert list(tmp_path.iterdir()) == [story]


def test_unknown(tmp_path):
    """Reject unsupported releases before spawning an interpreter."""
    story = tmp_path / "zork1.z3"
    story.write_bytes(b"")
    with pytest.raises(ValueError, match="unsupported"):
        specialized_win.main([str(story)])


def test_incomplete(monkeypatch):
    """A maximum score alone cannot certify entry into the barrow."""
    story = Path("target/zork1.z3")
    monkeypatch.setitem(
        specialized_win.POLICIES,
        specialized_win.endings.ZORK,
        ("zork1", lambda *_, report: ["score"]),
    )
    monkeypatch.setattr(plan_study, "invoke", lambda *_: plan_study.ENDINGS["zork1"][1])
    with pytest.raises(ValueError, match="unverified ending"):
        specialized_win.main([str(story)])

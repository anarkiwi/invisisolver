"""Check autonomous replay scoring independently of the private panel."""

import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from tools import budget_score, repair_study


def test_progress():
    """Repeated changes cannot be spent twice and gaps break contiguous runs."""

    def seq(text):
        return list(enumerate(text, 1))

    score = budget_score.progress(seq("aabcde"), seq("axbcze"))
    assert score["longest"] == 2 and score["prefix"] == 1
    assert score["matched"] == 4 and score["deepest"] == 6
    assert score["islands"] == 3
    assert score["alignment"] == [[1, 1], [3, 3], [4, 4], [6, 6]]
    assert budget_score.progress([], [])["islands"] == 0
    assert budget_score.progress(seq("ab"), seq("bab"))["matched"] == 2
    item = ("parent:1", 2, 3)
    assert list(budget_score.events([[("global:0", 1, 2)], [item]])) == [(2, {item})]


def test_ledger(tmp_path, monkeypatch, capsys):
    """Compare genuine prompt replays and pin input digests across resumptions."""
    game = "zork1"
    solver = Path("target/release/invisisolver")
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    digest = repair_study.digest(story)
    (tmp_path / story.name).write_bytes(data)
    oracle = tmp_path / "quality-panel" / game
    oracle.mkdir(parents=True)
    hand = {
        "seed": 1,
        "story": list(data[2:4] + data[18:24] + data[28:30]),
        "rules": [{"locations": [[44, 180]]}],
    }
    (oracle / "recover.rules").write_text(json.dumps(hand))
    fixture = {"inputs": {"story": digest}, "seeds": {"1": {"turns": []}}}
    (tmp_path / f"fidelity-{game}.json").write_text(json.dumps(fixture))
    (tmp_path / "manifest.json").write_text(
        json.dumps({"seed": 1, "arms": budget_score.ARMS, "seconds": 10})
    )
    monkeypatch.setattr(budget_score, "GAMES", (game,))
    for policy in budget_score.ARMS:
        (tmp_path / policy).mkdir()
        row = dict.fromkeys(budget_score.WORK + budget_score.NATIVE, 1)
        row.update(
            arm=policy,
            seconds=10,
            seed=1,
            story_sha256=digest,
            win=False,
            commands=["look"],
        )
        (tmp_path / policy / f"{game}.json").write_text(json.dumps(row))
    cli = list(map(str, [tmp_path, "--target", tmp_path, "--vm", solver]))
    budget_score.main(cli)
    result = json.loads(capsys.readouterr().out)
    assert result["bidirectional"][game]["replayed"] == 1
    assert result["forward"][game]["solved"] == 0
    assert result["forward"][game]["matched"] == 0
    assert result["forward"][game]["native"]["matched"] == 1
    budget_score.main(cli)
    assert json.loads(capsys.readouterr().out) == result
    with pytest.raises(ValueError, match="mismatched oracle"):
        budget_score.compare(story, dict(hand, seed=2), fixture, [])
    with pytest.raises(ValueError, match="inconsistent native"):
        row["seed"] = 2
        (tmp_path / policy / f"{game}.json").write_text(json.dumps(row))
        budget_score.measure(
            SimpleNamespace(target=tmp_path, study=tmp_path), game, policy
        )
    (tmp_path / "manifest.json").write_text('{"seed":42}')
    with pytest.raises(ValueError, match="changed scoring"):
        budget_score.main(cli)

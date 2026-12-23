"""Check a first callback, the next move and matched-input protections."""

import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from tools import budget_score, repair_study, time_audit


def example():
    """A real door change followed by travel from the same prompt."""
    return {
        **dict.fromkeys(time_audit.COUNTERS, 1),
        "first_event": ["wait"] * 8,
        "first_event_changes": [["attribute:182:11", 0, 1]],
        "first_move": ["wait"] * 8 + ["in"],
    }


def test_event():
    """Reject a spliced path, an incorrect delta or an unchanged room."""
    args = SimpleNamespace(
        target=Path("target"), solver=Path("target/release/invisisolver")
    )
    report = example()
    result = time_audit.diagnostics(args, "planetfall", report)
    assert result["destination"] == 167
    assert result["first_move"][-1] == "in"
    for key, value in (
        ("first_move", ["in"]),
        ("first_move", ["wait"] * 9),
        ("first_move", ["wait"] * 8 + ["u"]),
        ("first_event_changes", [["attribute:182:11", 1, 0]]),
        ("first_event_changes", []),
    ):
        with pytest.raises(ValueError):
            time_audit.diagnostics(args, "planetfall", dict(report, **{key: value}))
    assert "destination" not in time_audit.diagnostics(
        args,
        "planetfall",
        dict(report, first_event=[], first_move=[], first_event_changes=[]),
    )


def fixture(root, game, digest, candidate):
    """Create a matched pair of reports with variable search progress."""
    out = root / "bidirectional"
    out.mkdir(parents=True)
    inputs = root / f"{game}.json"
    data = {"story_sha256": digest, "commands": ["wait", "in"]}
    metrics = dict.fromkeys(budget_score.WORK + budget_score.NATIVE, 0)
    commands = []
    if candidate:
        data["timers"] = []
        metrics.update(example())
        commands = metrics["first_move"]
    inputs.write_text(json.dumps(data))
    manifest = {
        "games": [game],
        "arms": budget_score.ARMS,
        "seed": 1,
        "seconds": 5,
        "inputs": {str(inputs): repair_study.digest(inputs)},
    }
    (root / "manifest.json").write_text(json.dumps(manifest))
    metrics.update(
        arm="bidirectional",
        commands=commands,
        depth=len(commands),
        seed=1,
        seconds=5,
        story_sha256=digest,
        win=False,
    )
    (out / inputs.name).write_text(json.dumps(metrics))


def test_pair(tmp_path, monkeypatch, capsys):
    """Record the replay diagnostics for two search versions under one ledger."""
    game = "planetfall"
    monkeypatch.setattr(budget_score, "GAMES", (game,))
    story = Path("target/planetfall.z3")
    digest = repair_study.digest(story)
    data = story.read_bytes()
    (tmp_path / story.name).write_bytes(data)
    hand = tmp_path / "quality-panel" / game
    hand.mkdir(parents=True)
    (hand / "recover.rules").write_text(
        json.dumps(
            {
                "story": list(data[2:4] + data[18:24] + data[28:30]),
                "seed": 1,
                "rules": [{"locations": [[52, 167]]}],
            }
        )
    )
    turns = [{"main": {"deltas": example()["first_event_changes"]}}]
    (tmp_path / f"fidelity-{game}.json").write_text(
        json.dumps({"inputs": {"story": digest}, "seeds": {"1": {"turns": turns}}})
    )
    base, study = tmp_path / "base", tmp_path / "study"
    fixture(base, game, digest, False)
    fixture(study, game, digest, True)
    argv = list(
        map(
            str,
            [
                study,
                "--target",
                tmp_path,
                "--baseline",
                base,
                "--vm",
                "target/release/invisisolver",
            ],
        )
    )
    time_audit.main(argv)
    result = json.loads(capsys.readouterr().out)
    assert result["eqsat"][game]["time"]["destination"] == 167
    assert result["eqsat"][game]["matched"] == 1
    assert result["bidirectional"][game]["locations"] == 0
    assert result["eqsat"][game]["locations"] == 1
    check_mismatch(base, game, digest, argv)


def check_mismatch(base, game, digest, argv):
    """Reject stale models and changes to the frozen comparison."""
    path = base / f"{game}.json"
    path.write_text(json.dumps({"story_sha256": digest, "commands": ["in", "wait"]}))
    with pytest.raises(ValueError, match="changed or missing"):
        time_audit.main(argv)
    file = base / "manifest.json"
    manifest = json.loads(file.read_bytes())
    manifest["inputs"][str(path)] = repair_study.digest(path)
    file.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="changed search model"):
        time_audit.main(argv)
    manifest["seconds"] = 6
    file.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="incompatible search protocol"):
        time_audit.main(argv)

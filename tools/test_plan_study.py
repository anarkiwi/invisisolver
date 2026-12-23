"""Validate protected work, paired route identity and replay failures."""

import json
import subprocess

import pytest

from tools import plan_study


def test_comparison(tmp_path, monkeypatch, capsys):
    """Compare controlled successful, altered, invalid and rejected IR runs."""
    game = "planetfall"
    monkeypatch.setattr(plan_study, "ENDINGS", {game: ("promotion", "80/80")})
    root = tmp_path / "target"
    story, guide = plan_study.inputs(root, game)
    guide.parent.mkdir(parents=True)
    rust, ir, vm = (root / name for name in ("rust", "ir", "dfrotz"))
    for file in (story, guide, rust, ir, vm):
        file.write_text(file.name, encoding="utf8")

    def execute(command, **kwargs):
        exe = command[0]
        if exe == vm:
            text = "loss" if kwargs["input"] == "quit\n" else "promotion 80/80"
            return subprocess.CompletedProcess(command, 0, text)
        seed = int(command[-1])
        row = {
            "commands": ["wait"],
            "seed": seed,
            "story_sha256": plan_study.repair_study.digest(story),
            "guide_sha256": plan_study.repair_study.digest(guide),
            "solved": True,
        }
        if exe == ir:
            row.update(
                [
                    {},
                    {"commands": ["north"], "probes": 2},
                    {"commands": ["quit"]},
                    {"seed": 1},
                    {"commands": ["multiple\nlines"]},
                ][seed - 1]
            )
        return subprocess.CompletedProcess(command, 0, json.dumps(row))

    monkeypatch.setattr(plan_study.subprocess, "run", execute)
    args = list(
        map(
            str,
            [
                tmp_path / "study",
                "--baseline-solver",
                rust,
                "--solver",
                ir,
                "--vm",
                vm,
                "--target",
                root,
                "--seeds",
                5,
            ],
        )
    )
    plan_study.main(args)
    result = json.loads(capsys.readouterr().out)
    assert result["arms"]["ir"]["gates"] == {"replay": "fail"}
    assert result["summary"][game] == {
        "cases": 5,
        "solved": [5, 2],
        "length": [5, 2],
        "probes": [5, 3],
        "identical": 1,
        "matched_work": 1,
    }
    assert "dfrotz" in result["differences"]["planetfall-3"][1]["error"]
    assert len(result["differences"]) == 4
    plan_study.main(args)
    assert json.loads(capsys.readouterr().out) == result
    with pytest.raises(ValueError, match="positive"):
        plan_study.main([*args[:-1], "0"])
    guide.write_text("modified", encoding="utf8")
    with pytest.raises(ValueError, match="changed study"):
        plan_study.main(args)

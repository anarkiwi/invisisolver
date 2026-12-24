"""Check assisted reconstructions against the native VM and dfrotz."""

import json

import pytest

from tools import model, plan_study, planet_resources as resources, room_history


@pytest.mark.parametrize("seed", ["1", "2"])
def test_resources(tmp_path, capsys, seed):
    """Remove actor and transport controls before planning and verify transfers."""
    args = room_history.parser_for(__doc__).parse_args(["--seed", seed])
    story, guide = plan_study.inputs(args.target, "planetfall")
    source = plan_study.invoke([args.solver, story, "--planetfall", guide, seed])
    turns = room_history.replay(args, json.loads(source)["commands"])
    goals = resources.strip(room_history.extract(turns, 113))
    assert all(room != 115 for room, _, _ in goals)
    assert not any(
        cmd
        and any(noun in cmd for noun in ("lever", "shiny", "speck", "good bedistor"))
        for _, cmd, _ in goals
    )
    fixture = tmp_path / "goals.json"
    fixture.write_text(json.dumps(goals), encoding="utf8")
    resources.main([str(fixture), "--seed", seed])
    result = json.loads(capsys.readouterr().out)
    changes = result["changes"]
    assert [v for _, v in changes["attribute:119:11"]] == [1, 0, 1]
    turns = room_history.replay(args, result["commands"])
    board = [
        (t["turn"], old, new)
        for t in turns
        for k, old, new in model.deltas(t)
        if k == "parent:46"
    ]
    pickup, use = board
    assert pickup[1:] == (241, 52)
    assert pickup[0] < use[0]
    assert use == (changes["global:59"][0][0], 52, 0)
    assert changes["global:55"][0][1] == 1


def test_missing_board(monkeypatch):
    """A projected repair cannot consume a board still held elsewhere."""
    monkeypatch.setattr(room_history, "replay", lambda *_: [])
    fields = {
        k: {"initial": v}
        for k, v in {
            "global:0": 131,
            "parent:46": 241,
            "parent:198": 0,
            "global:59": 0,
        }.items()
    }
    with pytest.raises(ValueError, match="parent:46"):
        resources.achieve(resources.DEFENSE, (fields,), None, [])

"""Check blind dependency recovery separately from the assisted win."""

from itertools import permutations
import json
from types import SimpleNamespace

import pytest

from tools import (
    joint_plan,
    joint_replay,
    model,
    plan_study,
    puzzle_study,
    room_history,
)


def test_joint_conflict():
    """Separate positive writes cannot witness a conjunction across a delete."""
    compiler = SimpleNamespace(rooms={1}, boundaries={})
    state = {"door": 0, "floor": 0}
    tests = [("door", [1], True), ("floor", [1], True)]
    rows = [
        {"guards": [], "commands": ["board"], "effects": {"door": 1, "floor": 0}},
        {"guards": [], "commands": ["select"], "effects": {"door": 0, "floor": 1}},
    ]
    site = {"room": 1, "rows": rows}
    with pytest.raises(ValueError, match="exhausted"):
        joint_plan.regress(compiler, state, site, tests, 100)
    rows.append({"guards": [tests[1]], "commands": ["wait"], "effects": {"door": 1}})
    path = joint_plan.regress(compiler, state, site, tests, 100)
    assert [a.commands for a in path] == [["select"], ["wait"]]


def test_joint_win(tmp_path, capsys):
    """Recover repairs, custody, controller and selector from one terminal PC."""
    args = room_history.parser_for(__doc__).parse_args([])
    story, guide = plan_study.inputs(args.target, "planetfall")
    source = plan_study.invoke([args.solver, story, "--planetfall", guide, "1"])
    trace = room_history.replay(args, json.loads(source)["commands"])
    fixture = tmp_path / "assisted.json"
    fixture.write_text(
        json.dumps(list(joint_replay.windows(room_history.extract(trace, 113)))),
        encoding="utf8",
    )
    assert "red goo" not in fixture.read_text(encoding="utf8")
    joint_replay.main(["78302", "--fixture", str(fixture)])
    report = json.loads(capsys.readouterr().out)
    (crossing,) = [c for c in report["cuts"] if c["motion"]]
    assert report["count_limit"] == "global:54"
    assert crossing["required_for"] == [13, 131, 190]
    assert crossing["motion"]["room"] == 103
    assert {p["room"] for p in report["pickups"]} == {85, 126}
    assert {r["test"][0] for r in report["repairs"]} == {
        "global:55",
        "global:59",
        "global:117",
    }
    (entrance,) = report["entrances"]
    assert {t[0] for t in entrance["tests"]} >= {
        "global:174",
        "attribute:119:11",
        "global:55",
        "global:59",
        "global:117",
    }
    replay = report["replay"]
    assert [v for _, v in replay["changes"]["attribute:119:11"]] == [1, 0, 1]
    assert replay["commands"][-1:] == entrance["commands"]
    assert "fire laser at speck" not in replay["commands"]
    assert report["remote"][0]["test"][0] == "attribute:119:11"
    assert room_history.current(room_history.replay(args, replay["commands"])) == 190
    check_pool(args, report["pools"], replay["commands"])


def check_pool(args, pools, commands):
    """Only the identities of two consumed portions vary across these replays."""
    (pool,) = pools
    choices = {int(item): words[0] for item, words in pool["choices"].items()}
    assert set(choices) == {27, 44, 249}
    slots = [i for i, cmd in enumerate(commands) if cmd in choices.values()]
    assert len(slots) == 2
    for pair in permutations(choices, 2):
        variant = commands.copy()
        for index, item in zip(slots, pair, strict=True):
            variant[index] = choices[item]
        trace = room_history.replay(args, variant)
        for index, item in zip(slots, pair, strict=True):
            changes = list(model.deltas(trace[index + 1]))
            assert (f"parent:{item}", pool["parent"], 0) in changes
            assert any(
                k == pool["reset"] and old and not new for k, old, new in changes
            )
        assert puzzle_study.ending(args, "planetfall", args.seed, variant)

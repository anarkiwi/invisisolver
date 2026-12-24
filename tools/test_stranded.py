"""Audit independent actor, callback, helper and missing producer cases."""

import json
from types import SimpleNamespace

from tools import location_plan, stranded


def test_lost_helper_and_timer(capsys):
    """A direct call restores a command binding without fabricating an arrival."""
    args = ["target/planetfall.z3"]
    stranded.main(args + ["--without-helpers"])
    before = json.loads(capsys.readouterr().out)
    stranded.main(args)
    after = json.loads(capsys.readouterr().out)

    def shuttle(report):
        return next(
            r for r in report["findings"] if r["test"] == ["global:113", [0], False]
        )

    assert shuttle(before)["status"] == "unbound helper"
    assert shuttle(before)["origins"]["34808"]["object"] == [33231]
    assert shuttle(after)["commands"] == [32748]
    assert shuttle(after)["status"] == "blocked command"
    assert any(
        r["test"] == ["global:108", [1], True] and r["status"] == "actor or timer"
        for r in after["findings"]
    )


def test_resources():
    """Exclude initial facts, distinguish wrong values, and keep alias evidence."""
    state = {"global:1": 0, "global:2": 0, "global:3": 0, "parent:4": 1}
    rules = [
        {"routine": 10, "effects": {"global:1": 1}},
        {"routine": 20, "effects": {"global:2": 1}},
    ]
    index = SimpleNamespace(
        roots={10: ["property:9:14"], 20: ["get <direct>"]},
        functions={root: {"effects": [], "guards": {}} for root in [10, 20]},
        roles={},
        writers={"global:3": [("20:21", {"word": 3})], "parent:*": [("10:11", {})]},
        sites={"20:21": (20, {}, [])},
    )
    compiler = SimpleNamespace(index=index, initial=state, rules=rules)
    table = location_plan.Table([location_plan.Arc(0, 0, rules[1], ("get",))], state)
    report = stranded.Audit(compiler, table, [9]).report(
        [
            ("global:1", [1], True),
            ("global:2", [0], False),
            ("global:3", [2], True),
            ("global:3", [3], True),
            ("parent:4", [1], False),
        ]
    )
    assert set(report["fixed"]) == {"global:1", "global:3", "parent:4"}
    assert report["counts"] == {
        "actor or timer": 1,
        "no direct writer": 2,
        "unprojected": 1,
    }
    assert report["findings"][-1]["aliases"] == ["10:11"]
    assert all(row["test"][0] != "global:2" for row in report["findings"])

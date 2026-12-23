"""Exercise joint regression and story-only transition extraction."""

import json

from tools import finite, finite_plan


def test_interference():
    """Relaxed domains can contain every target despite mutually exclusive writes."""
    initial = {"x": 0, "y": 0}
    rules = [
        {"guards": [], "effects": {"x": 1, "y": 0}},
        {"guards": [["x", [0], False]], "effects": {"x": 0, "y": 1}},
        {"guards": [["x", [0], True], ["x", [1], True]], "effects": {"x": 2}},
        {
            "guards": [],
            "effects": {"y": 2},
            "params": [["action", [4], False]],
            "actions": [4],
        },
    ]
    domains, enabled = finite_plan.closure(initial, rules)
    assert enabled == [0, 1] and domains == {"x": {0, 1}, "y": {0, 1}}
    report = {
        "initial": initial,
        "domains": domains,
        "rules": rules,
        "enabled": enabled,
    }
    assert finite_plan.search(report, {"x": 1, "y": 1}, 100)["status"] == "exhausted"
    assert finite_plan.search(report, {"y": 1}, 1)["status"] == "bounded"
    assert finite_plan.search(report, {"y": 1}, 10)["rules"] == [0, 1]
    assert finite_plan.search(report, {"y": 2}, 10)["fields"] == ["y"]
    assert finite_plan.regress([], rules[2], domains) is None


def test_repair(capsys):
    """Recover the socket predicates and joint installation without a replay."""
    finite.main(
        ["target/planetfall.z3", "--terminal-pc", "78302", "--goal", '{"global:55":1}']
    )
    report = json.loads(capsys.readouterr().out)
    path = report["plan"]["rules"]
    steps = [report["rules"][i] for i in path]
    assert {r["pc"] for r in steps[:-1]} == {75295, 75524}
    repair = steps[-1]
    assert path[-1] in report["victory"]["rules"]
    assert repair["effects"] == {"global:55": 1, "parent:84": 176}
    assert ["parent:71", [176], False] in repair["guards"]
    assert ["direct", [84], True] in repair["params"]
    assert ["indirect", [176], True] in repair["params"]
    assert report["domains"]["global:55"] == [0, 1]
    assert any(r.get("exit") and "parent:52" in r["effects"] for r in report["rules"])
    assert any(
        r["effects"].get("parent:84") == 52 and ["direct", [84], True] in r["params"]
        for r in report["rules"]
    )

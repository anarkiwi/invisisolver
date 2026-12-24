"""Check static closure against the independent Planetfall guide."""

import json
from pathlib import Path

from tools import plan_study, room_closure


def test_planetfall(tmp_path, capsys):
    """Recover the pseudo-object callback and independently prove the ending."""
    story, guide = plan_study.inputs(Path("target"), "planetfall")
    solution = json.loads(
        plan_study.invoke(
            ["target/release/invisisolver", story, "--planetfall", guide, "1"]
        )
    )
    path = tmp_path / "commands"
    path.write_text("\n".join(solution["commands"]), encoding="utf8")
    room_closure.main([str(story), "--commands", str(path), "--terminal-pc", "78302"])
    report = json.loads(capsys.readouterr().out)
    assert report["walking"]["rooms"] == [24, 56, 209, 229]
    assert report["walking"]["blocked"][0]["missing"][0]["field"] == "attribute:182:11"
    assert report["unreached"] == report["audit"]["missed"] == []
    assert len(report["audit"]["visited"]) == 65
    assert len(report["waves"][-1]["rooms"]) == 105
    assert {"77584:77585", "41402:41440"} <= report["sites"].keys()
    goal = report["terminal"]
    assert [(c["pc"], c["event"]) for c in goal["location_calls"]] == [(23126, 6)]
    assert goal["equivalent"] and goal["roots"] == ["property:190:14"]
    assert {g["field"] for g in goal["guards"] if g.get("writers")} == {
        "global:55",
        "global:59",
        "global:117",
    }
    assert any(g["field"] == "input:0" and g.get("in") == [6] for g in goal["guards"])

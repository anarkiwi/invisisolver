"""Exercise the budget report against the release binary and independent replay."""

import csv
import json
from pathlib import Path

import pytest

from tools import progress


@pytest.mark.parametrize("planner", ["causal", "destination"])
def test_planner_curve(capsys, planner):
    """A small rule set reaches the kitchen and then exhausts its frontier."""
    progress.main(
        [
            "target/zork1.z3",
            "tests/oracles/zork1.json",
            "--model",
            "tests/plans/house.json",
            *(["--destination"] if planner == "destination" else []),
            "--budgets",
            "1",
            "50",
            "--seeds",
            "1",
            "2",
        ]
    )
    report = json.loads(capsys.readouterr().out)
    assert report["mode"] == planner
    assert report["supplied"]["handwritten_rules"] == 7
    early, later = report["series"]
    assert early["mean_retained_on_replay"] == 0
    assert early["runs"][0]["search"]["probes_since_progress"] == 1
    assert early["runs"][0]["replay"]["probes_per_new"] is None
    assert early["runs"][0]["efficiency"]["probes_per_retained"] is None
    assert early["runs"][0]["replay"]["dependencies"]["equip"] == ["enter-house"]
    assert later["trials"] == later["replayed"] == 2
    assert later["wins"] == 0
    for row in later["runs"]:
        assert row["stop"] == "frontier"
        assert row["probes"] == row["search"]["last_progress_probe"] == 4
        if planner == "destination":
            assert row["search"]["navigation"]["verified_steps"] == 0
        replay = row["replay"]
        assert replay["coverage"] == 1 / 48
        assert replay["score"] == 10
        assert replay["probes_per_new"] == 4
        assert "equip" in replay["ready"]
        assert replay["live_total"] == 19


def test_guided_replay(tmp_path, capsys):
    """Count a withheld live requirement only while it remains satisfied."""
    story = Path("target/discovery.z3")
    oracle = tmp_path / "oracle.json"
    spec = {
        "version": 2,
        "story_sha256": progress.digest(story),
        "milestones": [
            {"id": "start", "reach": "room=Depot"},
            {"id": "stay", "reach": "room=Depot", "live": True},
            {"id": "arrive", "reach": "room=Tower", "after": ["start"]},
        ],
        "require": ["arrive", "stay"],
        "win": "ended",
        "never": "death",
    }
    args = [
        str(story),
        str(oracle),
        "--case",
        "tower",
        "--suite",
        "tests/study-discovery.json",
        "--budgets",
        "1",
        "50",
    ]
    for required in (["arrive", "stay"], ["arrive"]):
        spec["require"] = required
        oracle.write_text(json.dumps(spec))
        progress.main(args)
        report = json.loads(capsys.readouterr().out)
        assert not report["supplied"]["milestone_graph"]
        miss, hit = report["series"]
        assert miss["replayed"] == miss["wins"] == 0
        assert miss["runs"][0]["replay"] is None
        assert hit["win_rate"] == int("stay" not in required)
        row = hit["runs"][0]
        assert row["search"]["candidate_links"] >= 4
        assert row["search"]["children_per_parent"] == 1
        assert row["search"]["resolved_links"] == 4
        assert row["search"]["resolved_death_links"] == 1
        assert row["search"]["skipped_deaths"] > 0
        assert row["replay"]["win"]
        assert row["replay"]["death_banners"] == 0
        assert row["replay"]["live_missing"] == ["stay"]
        assert row["replay"]["retained"] == 2
        assert row["replay"]["new"] == 1
        assert row["efficiency"]["probes_per_retained"] == row["probes"] / 2
        assert row["replay"]["probes_per_new"] == row["probes"]


def test_saved_report_table(tmp_path, capsys):
    """Read older reports, preserving misses and counting shared conditions once."""
    before, after = tmp_path / "before", tmp_path / "after"
    row = {
        "budget": 10,
        "seed": 1,
        "probes": 10,
        "stop": "budget",
        "replay": None,
        "search": {"fresh": 2, "duplicates": 6},
    }
    report = {
        "story_sha256": "a" * 64,
        "mode": "guided",
        "depth": 4,
        "series": [{"runs": [row]}],
    }
    before.write_text(json.dumps(report))
    report["mode"] = "destination"
    row["replay"] = {"passed": False, "retained": 2}
    row["search"] = {
        "expanded": 0,
        "duplicates": 0,
        "pending": 12,
        "parser": {
            "modeled": 8,
            "matched": 6,
            "unresolved": {
                "take box": {
                    "prerequisites": {"open": ["unlocked", "powered", "reachable"]}
                },
                "take lamp": {"prerequisites": {"open": ["powered"], "lit": []}},
            },
        },
        "recovery": {"suppressed": 3, "opened": 4},
    }
    after.write_text(json.dumps(report))
    progress.main(["--table", str(before), str(after)])
    miss, hit = csv.DictReader(capsys.readouterr().out.splitlines(), delimiter="\t")
    assert miss["duplicate_fraction"] == "0.75"
    assert miss["retained"] == miss["candidate_gates"] == miss["pending"] == ""
    assert hit["duplicate_fraction"] == ""
    assert hit["parser_match_fraction"] == "0.75"
    assert hit["candidate_gates"] == "2"
    assert hit["missing_facts"] == "3"
    assert hit["opened"] == "4"
    assert hit["pending"] == "12"
    assert hit["probes_per_retained"] == "5.0"


def test_unmet_gates():
    """One satisfied alternative discharges a gate even at step zero."""
    gate = [{"any": [["a", "b"], {"earlier": "c"}]}, "d"]
    assert progress.unmet(gate, {"a": 0}) == [{"any": [["b"], {"earlier": "c"}]}, "d"]
    assert progress.unmet(gate, {"c": 0}) == ["d"]


def test_reject_invalid_inputs():
    """Fail before a mismatched story or duplicate seed distorts the denominator."""
    args = ["target/discovery.z3", "tests/oracles/zork1.json", "--case", "house"]
    with pytest.raises(ValueError, match="release"):
        progress.main(args)
    with pytest.raises(SystemExit):
        progress.main(args + ["--seeds", "1", "1"])
    with pytest.raises(SystemExit):
        progress.main(args + ["--depth", "1"])
    with pytest.raises(SystemExit):
        progress.main(args + ["--destination"])
    with pytest.raises(SystemExit):
        progress.main(
            args[:2]
            + [
                "--model",
                "tests/plans/house.json",
                "--destination",
                "--domain",
                "unused.json",
            ]
        )
    with pytest.raises(RuntimeError):
        progress.invoke(["target/release/invisisolver", "--oracle"])


def test_single_destination():
    """Reach a named room without supplying a milestone graph."""
    command = [
        "target/release/invisisolver",
        "target/zork1.z3",
        "--navigate",
        "tests/plans/house.json",
        "room=Kitchen",
        "4",
        "1",
    ]
    partial = progress.invoke(command + ["3"])
    assert partial["blocked"]["reason"] == "budget"
    planned = progress.invoke(command + ["4"])
    assert planned["passed"]
    assert planned["inputs"] == ["north", "east", "open window", "west"]
    assert planned["verdict"]["score"] == 10

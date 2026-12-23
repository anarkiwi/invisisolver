"""Validate benchmark pairing and rejection of behavioral drift."""

import json
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch

import pytest

from tools import regress_bench as bench


@pytest.fixture(name="panel")
def panel_fixture(tmp_path):
    """Write a synthetic recovered panel with a physical goal override."""
    for game in bench.GAMES:
        folder = tmp_path / game
        (folder / "recover").mkdir(parents=True)
        (folder / "recover.rules").write_text('{"goal":"finish"}', encoding="utf8")
        diagnostics = {"goal": "in=key:box"} if game == "suspended" else {}
        row = {"executed": 10, "diagnostics": diagnostics}
        (folder / "recover/evidence.json").write_text(
            json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8"
        )
    return [str(tmp_path), "--baseline-solver", "before", "--solver", "after"]


def response(cmd, **fields):
    """Produce synthetic subprocess output."""
    report = {"commands": ["north"], "trials": 10, **fields}
    return CompletedProcess(cmd, 0, json.dumps(report).encode())


def test_paired(panel, capsys):
    """Each pair switches order, preserving the same task and candidate counters."""

    def solver(cmd, *, capture_output, check):
        assert capture_output and check
        assert cmd[2] == "--regress" and cmd[-1] == "1"
        assert cmd[3] == ("in=key:box" if cmd[1].stem == "suspended" else "finish")
        if cmd[0] == Path("after"):
            return response(cmd, vm_calls=3, cache_hits=7, cache_bytes=50)
        return response(cmd)

    ticks = [0, 8, 10, 15, 20, 22, 30, 37, 40, 41, 50, 53] * 3
    with patch.object(bench.subprocess, "run", side_effect=solver) as run, patch.object(
        bench, "perf_counter_ns", side_effect=ticks
    ):
        bench.main(panel)
    assert [str(c.args[0][0]) for c in run.call_args_list] == [
        "before",
        "after",
        "after",
        "before",
        "before",
        "after",
    ] * 3
    results = json.loads(capsys.readouterr().out)
    assert set(results) == {"zork1", "planetfall", "suspended"}
    for row in results.values():
        assert row["median_ms"] == {"baseline": 7e-6, "candidate": 3e-6}
        assert row["cache_hits"] == 7


@pytest.mark.parametrize("drift", ["commands", "trials", "other"])
def test_drift(panel, drift, capsys):
    """Reject changed behavior even when the command count is unchanged."""
    with patch.object(
        bench.subprocess,
        "run",
        side_effect=[response([]), response([], **{drift: ["east"]})],
    ), pytest.raises(ValueError, match=drift):
        bench.main(panel)
    assert not capsys.readouterr().out


def test_reference(panel):
    """Reject an invalid reference and empty benchmark."""
    with patch.object(
        bench.subprocess, "run", return_value=response([], trials=9)
    ), pytest.raises(ValueError, match="evidence"):
        bench.main(panel)
    with pytest.raises(SystemExit):
        bench.main([*panel, "--repeats", "0"])

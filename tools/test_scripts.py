"""Play every checked-in solution to its goal on a range of seeds."""

import json
from pathlib import Path
import subprocess

import pytest
from fixturecache import Manifest

from tools.stories import pinned

ORACLES = Path("tests/oracles")
UNWINNABLE = {"hypochondriac", "minizork2"}
SCRIPTS = Path("tests/scripts")
SEEDS = 5
REVERSED_SEEDS = 8
NAMES = sorted(path.stem for path in SCRIPTS.glob("*.rhai"))
COLOURS = ["red", "blue", "green"]


def story_path(name):
    """Return the exact release used by the solution."""
    return Path("target/zork1.z3") if name == "zork1" else pinned(name)


def run(name, script, seeds, *options):
    """Run a script on its pinned story and return its rows and messages."""
    story = story_path(name)
    done = subprocess.run(
        ["target/release/invisisolver", story, "--play", script]
        + [f"--seeds=1-{seeds}", *options],
        capture_output=True,
        text=True,
        check=False,
    )
    return [json.loads(line) for line in done.stdout.splitlines()], done.stderr


def play(name, script, *options):
    """Play a script and return the seeds that fail."""
    rows, messages = run(name, script, SEEDS, *options, "--trace")
    assert len(rows) == SEEDS, messages
    for row in rows:
        if row["passed"] and name not in UNWINNABLE:
            check_oracle(name, row)
    return [row["error"] or row["seed"] for row in rows if not row["passed"]]


def check_oracle(name, row):
    """Only the seed and typed inputs cross into the oracle process."""
    inputs = [turn["input"] for turn in row["turns"][1:]]
    assert len(inputs) == row["commands"]
    result = subprocess.run(
        [
            "target/release/invisisolver",
            story_path(name),
            "--oracle",
            ORACLES / f"{name}.json",
            "-",
        ],
        input=json.dumps({"seed": row["seed"], "inputs": inputs}),
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout or result.stderr
    assert json.loads(result.stdout)["passed"]


def test_every_story_has_a_solution():
    """Keep one script for each story up to V5."""
    stories = {
        name
        for name, entry in Manifest.load("tests/infocom.toml").items()
        if entry.filename.endswith((".z3", ".z4", ".z5"))
    }
    assert {path.stem for path in SCRIPTS.iterdir()} == stories | {"zork1"}
    assert {path.stem for path in ORACLES.glob("*.json")} == set(NAMES) - UNWINNABLE


@pytest.mark.parametrize("name", NAMES)
def test_solution(name):
    """A solution wins whatever the seed."""
    assert not play(name, SCRIPTS / f"{name}.rhai")


@pytest.mark.parametrize("name", NAMES)
def test_any_allowed_order(name):
    """Tasks without a constraint between them work in either order."""
    assert not play(name, SCRIPTS / f"{name}.rhai", "--shuffle")


@pytest.mark.parametrize("name", NAMES)
def test_constraints_matter(name):
    """Turning a declared constraint round loses."""
    rows, messages = run(name, SCRIPTS / f"{name}.rhai", REVERSED_SEEDS, "--order")
    assert rows, messages
    assert not [row for row in rows if row["verdict"] not in ("needed", "safer")]


@pytest.mark.parametrize("colour", COLOURS)
def test_moonmist_variation(colour, tmp_path):
    """The favourite colour picks another culprit and hiding place."""
    source = (SCRIPTS / "moonmist.rhai").read_text(encoding="utf-8")
    assert source.count("yes; yellow") == 1
    script = tmp_path / "moonmist.rhai"
    script.write_text(source.replace("yes; yellow", f"yes; {colour}"), encoding="utf-8")
    assert not play("moonmist", script)

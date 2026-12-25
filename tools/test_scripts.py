"""Play every checked-in solution to its goal on a range of seeds."""

import json
from pathlib import Path
import subprocess

import pytest
from fixturecache import Cache, Manifest

SCRIPTS = Path("tests/scripts")
SEEDS = "0-99"
COLOURS = ["red", "blue", "green"]


def play(name, script):
    """Play a script on its pinned story and return the seeds that fail."""
    if name == "zork1":
        story = Path("target/zork1.z3")
    else:
        entry = Manifest.load("tests/infocom.toml")[name]
        story = Cache().get(entry.sha256)
    if story is None:
        pytest.skip("run fixturecache fetch tests/infocom.toml")
    run = subprocess.run(
        ["target/release/invisisolver", story, "--play", script, f"--seeds={SEEDS}"],
        capture_output=True,
        text=True,
        check=False,
    )
    rows = [json.loads(line) for line in run.stdout.splitlines()]
    assert len(rows) == 100, run.stderr
    return [row for row in rows if not row["passed"]]


def test_every_story_has_a_solution():
    """Keep one script for each story up to V5."""
    stories = {
        name
        for name, entry in Manifest.load("tests/infocom.toml").items()
        if entry.filename.endswith((".z3", ".z4", ".z5"))
    }
    assert {path.stem for path in SCRIPTS.iterdir()} == stories | {"zork1"}


@pytest.mark.parametrize("name", sorted(path.stem for path in SCRIPTS.glob("*.rhai")))
def test_solution(name):
    """A solution wins whatever the seed."""
    assert not play(name, SCRIPTS / f"{name}.rhai")


@pytest.mark.parametrize("colour", COLOURS)
def test_moonmist_variation(colour, tmp_path):
    """The favourite colour picks another culprit and hiding place."""
    source = (SCRIPTS / "moonmist.rhai").read_text(encoding="utf-8")
    assert source.count("yes; yellow") == 1
    script = tmp_path / "moonmist.rhai"
    script.write_text(source.replace("yes; yellow", f"yes; {colour}"), encoding="utf-8")
    assert not play("moonmist", script)

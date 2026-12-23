"""Exercise catalog dispatch offline with the project's generated story."""

import json
from pathlib import Path
import subprocess
import sys

import pytest
from fixturecache import Cache, Entry, Manifest

from tools import inventory


def test_catalog():
    """Keep the compiled V3 games with endings represented in the target list."""
    manifest = Manifest.load("tests/infocom.toml")
    goals = json.loads(Path("tests/infocom.json").read_bytes())
    v3 = {name for name, entry in manifest.items() if entry.filename.endswith(".z3")}
    assert set(goals) == v3 - {"hypochondriac"}
    assert len({entry.sha256 for entry in manifest.values()}) == len(manifest)


def test_offline(tmp_path, monkeypatch):
    """A missing fixture cannot hide version errors, literal hits or misses."""
    monkeypatch.setenv("FIXTURECACHE_OFFLINE", "1")
    monkeypatch.setenv("FIXTURECACHE_DIR", str(tmp_path / "cache"))
    monkeypatch.delenv("FIXTURECACHE_SOURCES", raising=False)
    solver = Path("target/release/invisisolver")
    other = tmp_path / "unsupported"
    other.write_bytes(bytes([5]) + bytes(63))
    story = Path("target/counter.z3")
    cache = Cache()
    for path in (story, other):
        cache.put_file(path, Entry.from_file(path).sha256)
    games = {
        "missing": Entry("0" * 64),
        "v5": Entry.from_file(other),
        "clock": Entry.from_file(story),
        "seastalker": Entry.from_file(story),
    }
    out = tmp_path / "survey"
    inventory.inventory(
        solver, out, games, {"clock": "Tick.", "seastalker": "Expired."}
    )
    missing, v5, clock, blocked = map(
        json.loads, (out / "results.jsonl").read_text(encoding="utf-8").splitlines()
    )
    assert missing["missing"]
    assert v5["attempts"]["iw1"]["stop"] == "expected a V3 story"
    assert clock["attempts"]["iw1-literal"]["stop"] == "hit"
    assert "iw2" not in clock["attempts"]
    assert blocked["attempts"]["iw2-literal"]["stop"].startswith("no route")
    assert blocked["attempts"]["iw1-literal"]["depth"] == 1
    assert (out / "seastalker.txt").is_file()


def test_aborted(tmp_path, monkeypatch):
    """Timeout is distinct from a solver process failure."""
    assert inventory.attempt(["/usr/bin/false"], tmp_path / "error")["stop"] == "exit 1"

    def timeout(*args, **kwargs):
        raise subprocess.TimeoutExpired(args[0], kwargs["timeout"])

    monkeypatch.setattr(subprocess, "run", timeout)
    assert inventory.attempt([sys.executable], tmp_path / "time")["stop"] == "timeout"


def test_cached_endings(tmp_path):
    """Check pinned print addresses and exercise the sampler when locally primed."""

    manifest = Manifest.load("tests/infocom.toml")
    goals = json.loads(Path("tests/infocom.json").read_bytes())
    cache = Cache(offline=True)
    for name, goal in goals.items():
        story = cache.get(manifest[name].sha256)
        if story and goal.startswith("@"):
            assert story.read_bytes()[int(goal[1:], 16)] in {0xB2, 0xB3}, name
    story = cache.get(manifest["sampler"].sha256)
    if not story:
        pytest.skip("prime tests/infocom.toml for the sampler search")
    result = inventory.search(
        Path("target/release/invisisolver"),
        story,
        "sampler",
        goals["sampler"],
        tmp_path,
    )
    assert result["attempts"]["iw1"]["stop"] == "hit"
    assert (tmp_path / "sampler-iw1.log").read_text(encoding="utf-8").count(
        "goal reached:"
    ) == 1

"""Invert static forms from three V3 releases without demonstration inputs."""

from pathlib import Path

import pytest

from tools import bindings
from tools.test_producers import lift


def index(game):
    """Use grammar handlers only, without a prompt trace."""
    story = Path(f"target/{game}.z3")
    return bindings.compile_index(story, lift(story))


def single(compiled, command):
    """Require a unique interpretation."""
    (match,) = bindings.parse(compiled, command)
    return match


def test_aliases_and_ambiguity():
    """Verb synonyms, article handling, and aliases preserve object identity."""
    compiled = index("zork1")
    assert single(compiled, "Take the Leaflet.") == single(compiled, "get advert")
    assert single(compiled, "insert brass lantern into the trophy case") == {
        "routine": 35498,
        "template": "put <direct> in <indirect>",
        "actor": None,
        "direct": 146,
        "indirect": 197,
        "direction": None,
    }
    assert {row["direct"] for row in bindings.parse(compiled, "take lamp")} == {
        91,
        146,
        163,
    }
    assert single(compiled, "go west") == single(compiled, "w")
    assert single(compiled, "wait")["direct"] is None
    for cmd in (
        "",
        "open",
        "take lamp and knife",
        "insert lantern into",
        "unknown, west",
    ):
        assert not list(bindings.parse(compiled, cmd))


def test_orders():
    """Preserve the robot, travel destination and punctuation in cable names."""
    compiled = index("suspended")
    assert single(compiled, "Sensa, go to sub supply room") == {
        "routine": 42726,
        "template": "go to <direct>",
        "actor": 152,
        "direct": 138,
        "indirect": None,
        "direction": None,
    }
    assert single(compiled, "Poet, travel to weather control area")["direct"] == 96
    assert single(
        compiled, "Whiz, replace the nine-inch cable with the fourteen-inch cable"
    ) == {
        "routine": 43458,
        "template": "swap <direct> with <indirect>",
        "actor": 144,
        "direct": 42,
        "indirect": 11,
        "direction": None,
    }


def test_motion_and_actor():
    """Use story-specific direction codes and distinguish active actor objects."""
    compiled = index("planetfall")
    assert single(compiled, "Floyd, walk west") == {
        "routine": None,
        "template": "<direction>",
        "actor": 31,
        "direct": None,
        "indirect": None,
        "direction": 25,
    }
    assert single(compiled, "west") == single(compiled, "port")
    assert single(compiled, "floyd, get shiny fromitz board")["direct"] == 46
    assert single(compiled, "get ID card")["direct"] == 102


def test_release_mismatch():
    """Never join an unrelated release's object and grammar tables."""
    with pytest.raises(ValueError, match="mismatch"):
        bindings.compile_index(
            Path("target/zork1.z3"), {"story_sha256": "not this story"}
        )

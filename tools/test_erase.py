"""Exercise projection and conservative occurrence matching."""

import pytest

from tools import erase


def rule(i, cmd, after, *parents, room=3):
    """Construct a parent change at a single location."""
    changes = (
        [{"object": 1, "field": 4, "mask": 255, "before": 3, "after": after}]
        if after
        else []
    )
    return {
        "id": i,
        "cmd": cmd,
        "locations": [[2, room]],
        "changes": changes,
        "requires": list(parents),
    }


def model(*rules):
    """Build a panel with private metadata."""
    return {
        "story": [1],
        "seed": 1,
        "goal": "done",
        "rules": list(rules),
        "diagnostics": {},
    }


def test_projection():
    """Erasure projects direct edges and isolates mutable evidence."""
    full = model(
        rule(0, "a", 1), rule(1, "b", 2, 0), rule(2, "c", 4, 1), rule(3, "d", 5, 2, 0)
    )
    result = erase.remove(full, [1])
    assert result == {
        "story": [1],
        "seed": 1,
        "goal": "done",
        "rules": [rule(0, "a", 1), rule(1, "c", 4), rule(2, "d", 5, 1, 0)],
    }
    result["rules"][0]["changes"].clear()
    assert full["rules"][0]["changes"]
    with pytest.raises(ValueError):
        erase.remove(full, [4])
    with pytest.raises(ValueError):
        erase.measure(full, [1], full)


def test_recovered_chain():
    """Effects distinguish repeated commands in a reconstructed chain."""
    full = model(
        rule(0, "a", 1), rule(1, "b", 2, 0), rule(2, "b", 4, 1), rule(3, "d", 5, 2)
    )
    candidate = model(
        rule(0, "a", 1), rule(1, "d", 5, 2), rule(2, "b", 4, 3), rule(3, "b", 2, 0)
    )
    assert erase.measure(full, [1, 2], candidate) == {
        "withheld": 2,
        "generated": 2,
        "commands": 2,
        "effects": 2,
        "effect_only": 2,
        "ambiguous": 0,
        "incident": 3,
        "proposed_edges": 3,
        "recovered_edges": 3,
    }


def test_aliases_and_actor():
    """Aliases can match one occurrence only at the correct location."""
    full = model(rule(0, "lift", 1), rule(1, "wait", None))
    candidate = model(
        rule(0, "take", 1),
        rule(1, "take", 1),
        rule(2, "lift", 1, room=4),
        rule(3, "wait", None),
    )
    score = erase.measure(full, [0, 1], candidate)
    assert (score["commands"], score["effect_only"], score["effects"]) == (2, 1, 0)


def test_alternating_paths_and_cycles():
    """Only forced assignments can contribute edge evidence."""
    full = model(rule(0, "a", 1), rule(1, "b", 2, 0), rule(2, "b", 4, 1))
    either = dict(
        rule(1, "b", None, 0), outcomes=[r["changes"][0] for r in full["rules"][1:]]
    )
    for n in (1, 2, 3):
        candidate = model(rule(0, "a", 1), *(dict(either, id=i + 1) for i in range(n)))
        score = erase.measure(full, [1, 2], candidate)
        assert score["ambiguous"] == score["effects"] == min(n, 2)
        assert score["recovered_edges"] == 0
    forced = model(rule(0, "a", 1), either, rule(2, "b", 4, 1))
    assert erase.measure(full, [1, 2], forced)["recovered_edges"] == 2


def test_subset():
    """A partial prediction earns only effect-only credit."""
    full = model(rule(0, "a", 1))
    full["rules"][0]["changes"].append(
        {"object": 2, "field": 1, "mask": 9, "before": 0, "after": 9}
    )
    score = erase.measure(full, [0], model(rule(0, "a", 1)))
    assert (score["effect_only"], score["effects"]) == (1, 0)

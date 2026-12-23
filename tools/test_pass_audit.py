"""Check that only command transitions in the requested replay are credited."""

from hashlib import sha256
import json
from pathlib import Path

import pytest

from tools import pass_audit


def predicate(field, value, exclude=False, forward=0, backward=1):
    """Make a one-value membership or exclusion demand."""
    return {
        "field": field,
        "values": [value],
        "exclude": exclude,
        "forward": forward,
        "backward": backward,
    }


def test_matches():
    """Exclude boot and true-to-true writes, retaining repeated achievements."""
    fields = {
        "parent:7": {
            "initial": 0,
            "changes": [
                (0, 0, 8),
                (1, 8, 9),
                (2, 9, 0),
                (3, 0, 8),
                (4, 8, 0),
                (5, 0, 9),
            ],
        }
    }
    rows = list(
        pass_audit.matches(
            fields,
            [
                predicate("parent:7", 0, True),
                predicate("parent:7", 9, forward=None),
                predicate("parent:7", 1, backward=None),
                predicate("input:0", 8),
            ],
        )
    )
    joined, missing = rows
    assert joined["boot"] and joined["turns"] == [3, 5] and joined["first"] == 3
    assert not missing["boot"] and missing["turns"] == [1, 5]
    assert missing["group"] == "backward_only"


def test_audit(tmp_path, capsys):
    """Replay one real command and reject conflicting identities or an absent win."""
    story = Path("target/planetfall.z3")
    report = {
        "story_sha256": sha256(story.read_bytes()).hexdigest(),
        "seed": 1,
        "predicates": [predicate("global:70", 0, True), predicate("global:0", 56)],
    }
    evidence = {
        "native": {
            "after": {"seed-1": {"solved": 1, "length": 1, "commands": ["wait"]}}
        }
    }
    paths = [tmp_path / "input.json", tmp_path / "panel.json"]
    for path, value in zip(paths, (report, evidence)):
        path.write_text(json.dumps(value), encoding="utf8")
    pass_audit.main(list(map(str, [story, *paths])))
    result = json.loads(capsys.readouterr().out)
    assert result["groups"]["joined"] == {
        "predicates": 2,
        "boot": 1,
        "matched": 1,
        "turns": [1],
    }
    assert result["matches"][1]["first"] is None
    for wrong in ({"seed": 2}, {"story_sha256": "other"}):
        with pytest.raises(ValueError, match="mismatch"):
            pass_audit.audit(story, {**report, **wrong}, evidence, 1, None)
    evidence["native"]["after"]["seed-1"]["solved"] = 0
    with pytest.raises(ValueError, match="incomplete"):
        pass_audit.audit(story, report, evidence, 1, None)

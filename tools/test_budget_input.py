"""Check model export, vocabulary grounding and frozen-input isolation."""

import json
from pathlib import Path

import pytest

from tools import budget_input
from tools.test_producers import lift


def test_budget(tmp_path, capsys):
    """Join a real grammar to synthetic movement, number and object rules."""
    story = Path("target/planetfall.z3")
    ir = lift(story)

    def rule(params, actions, **extra):
        return {
            "params": [[key, [value], True] for key, value in params.items()],
            "actions": actions,
            "effects": {"global:0": 3},
            "guards": [],
            **extra,
        }

    model = {
        "story_sha256": ir["story_sha256"],
        "forms": ir["grammar"]["forms"],
        "number_token": "intnum",
        "victory": {"pc": 4},
        "goal": {"global:0": 3},
        "enabled": [0, 1, 2],
        "plan": {"rules": [999]},
        "rules": [
            rule({"actor": 52, "direct": 29}, [120], exit="property:3:29"),
            rule({"direct": 212, "number": 384}, [116]),
            rule({"direct": 84, "indirect": 176}, [21]),
            rule({"action": 2}, [21]),
            rule({"direct": 84}, [21]),
        ],
    }
    path = tmp_path / "compiled.json"
    path.write_text(json.dumps(model))
    budget_input.main([str(story), str(path)])
    result = json.loads(capsys.readouterr().out)
    assert "plan" not in result and result["pc"] == 4
    assert result["fields"]["global:0"]["address"] == int.from_bytes(
        story.read_bytes()[12:14], "big"
    )
    rows = result["commands"]
    assert any(c["text"] == "wait" for c in rows)
    assert any(
        c["rules"] == [0] and c["actor"] == 52 and not c["objects"] for c in rows
    )
    assert any(
        c["rules"] == [1] and c["text"] == "type 384" and not c["objects"] for c in rows
    )
    assert any(c["rules"] == [2] and c["objects"] == [84, 176] for c in rows)
    assert all(not set(c["rules"]).intersection({3, 4}) for c in rows)
    model["story_sha256"] = "mismatch"
    with pytest.raises(ValueError, match="story mismatch"):
        budget_input.export(story, model, Path("target/release/invisisolver"))


def test_remote():
    """Keep the addressed robot separate from the direction number."""
    story = Path("target/suspended.z3")
    ir = lift(story)
    rule = {
        "params": [["actor", [144, 158, 142], True], ["direct", [26], True]],
        "actions": [1],
        "exit": "property:1:26",
    }
    model = {"rules": [rule], "forms": []}
    vocab = budget_input.Vocabulary(
        budget_input.bindings.compile_index(story, ir), model
    )
    assert set(vocab.commands(rule)) == {("whiz, w", 144, ()), ("iris, w", 158, ())}

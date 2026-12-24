"""Check that terminal recovery follows changed code and score data."""

from pathlib import Path

import pytest

from tools import dispatch, story_goal, story_score, victory_slice, world


def test_budget():
    """Move a deposit credit between items and invalidate the total separately."""
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    index = victory_slice.Slice(ir, roots, fields)

    def goal():
        return story_score.budget(index, ir["grammar"], 244)

    before = goal()
    assert (before["holder"], before["maximum"], len(before["items"])) == (197, 350, 19)
    assert before["visits"] == [27, 33, 82, 130]
    fields["property:27:12"] = fields.pop("property:10:12")
    after = goal()
    assert set(after["items"]) == set(before["items"]) - {10} | {27}
    fields["property:27:12"]["initial"] += 1
    with pytest.raises(ValueError, match="unaccounted"):
        goal()


def test_ambiguity(monkeypatch):
    """Restrict the text match to output sites and reject multiple live owners."""
    fn = {
        "effects": [{"op": "output", "pc": 101}, {"op": "call", "pc": 104}],
        "guards": {"101": [[83, True]]},
        "tests": {"83": {"value": {"ref": 0}}},
        "defs": {"0": {"op": "eq_any", "args": [{"input": 0}, {"word": 7}]}},
    }
    ir = {"functions": {"70": fn}}
    monkeypatch.setattr(
        story_goal, "decode", lambda *_: [(70, 101), (70, 104), (99, 111)]
    )
    result = story_goal.discover(None, None, ir, {70: ["property:47:17"]}, "zork1")
    assert (result["room"], result["event"]) == (47, 7)
    ir["functions"]["99"] = {"effects": [{"op": "output", "pc": 111}]}
    with pytest.raises(ValueError, match="expected one"):
        story_goal.output(None, None, ir, "win")
    with pytest.raises(ValueError, match="missing"):
        story_goal.output(None, None, ir, "")

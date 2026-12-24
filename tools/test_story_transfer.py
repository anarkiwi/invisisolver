"""Check transfer discovery against perturbed story guards and effects."""

from pathlib import Path

from tools import dispatch, story_transfer, world


def test_transfer():
    """Changing a guard must change the plan and separating the effects must reject it."""
    story = Path("target/zork3.z3")
    data = story.read_bytes()
    ir, _ = dispatch.expand(
        Path("target/release/invisisolver"),
        story,
        data,
        world.inventory(data),
        ["--handlers"],
    )

    def transfers():
        return list(story_transfer.transfers(ir, {59, 148}, room=0))

    (transfer,) = transfers()
    assert transfer == {
        "item": 148,
        "carrier": 110,
        "condition": "global:16",
        "value": 1,
        "released": [59],
        "commands": ["get hood", "get cloak"],
    }
    fn = ir["functions"]["64966"]
    field, literal = fn["defs"]["4"]["args"]
    field["global"]["slot"] = 17
    literal["word"] = 2
    ir["objects"]["59"] = "cape"
    (changed,) = transfers()
    assert changed["condition"] == "global:17"
    assert changed["value"] == 2
    assert changed["commands"] == ["get hood", "get cape"]
    fn["guards"]["65256"] = fn["guards"]["65256"][:-1]
    assert not transfers()

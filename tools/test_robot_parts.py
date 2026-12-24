"""Check that maintenance dependencies track the story's handler guards."""

from pathlib import Path

import pytest

from tools import blind_suspended, dispatch, robot_parts, world


def test_rebind():
    """A different power circuit and lens must change both jobs and dependencies."""
    story = Path("target/suspended.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    state = {k: f["initial"] for k, f in fields.items()}
    for handler, old, new in [(12, 69, 67), (80, 71, 68)]:
        fn = ir["functions"][str(2 * state[f"property:{handler}:11"])]
        (inside,) = (
            d
            for d in fn["defs"].values()
            if d["op"] == "inside" and d["args"][0] == {"word": old}
        )
        inside["args"][0]["word"] = new
    parts = robot_parts.Parts(data, ir, roots, fields)
    jobs = {
        k: (job, needs)
        for k, job, needs, _ in blind_suspended.hardware(state, 13, set(), 10, parts)
    }
    assert jobs["power"][1] == {"parent:67=72", "parent:70=74", "vision"}
    assert "rx4 ic" in jobs["parent:67=72"][0].command
    assert "rx3 ic" in jobs["optics"][0].command
    assert jobs["optics"][0].effects == (("parent:68", 80),)
    with pytest.raises(ValueError, match="missing fuse guard"):
        parts.power(13, 11)

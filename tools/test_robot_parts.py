"""Check that maintenance dependencies track the story's handler guards."""

from pathlib import Path

import pytest

from tools import blind_suspended, dispatch, robot_parts, world


@pytest.fixture(name="program")
def lifted_program():
    """Lift the maintenance routines and their initial object tree."""

    story = Path("target/suspended.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    state = {k: f["initial"] for k, f in fields.items()}
    return data, ir, roots, fields, state


def test_rebind(program):
    """A different power circuit and lens must change both jobs and dependencies."""
    data, ir, roots, fields, state = program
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


def test_installed(program):
    """Satisfied placements remove only the actions and tools they support."""
    data, ir, roots, fields, state = program
    parts = robot_parts.Parts(data, ir, roots, fields)

    def jobs():
        return {
            k: (job, needs)
            for k, job, needs, _ in blind_suspended.hardware(
                state, 13, {"wire:11"}, 10, parts
            )
        }

    state.update(
        {
            "parent:69": 72,
            "child:72": 69,
            "parent:73": 0,
            "parent:71": 80,
            "parent:78": 0,
        }
    )
    pending = jobs()
    assert "optics" not in pending and "parent:69=72" not in pending
    assert pending["sockets empty"][0].effects == (("parent:75", 155),)
    assert pending["power"][1] == {"vision", "parent:70=74"}
    assert pending["vision"][1] == {"panel open"}
    state.update({"parent:70": 74, "child:74": 70, "parent:75": 0})
    assert jobs()["tools"][0].command == "take grasper"
    opened, _, _, vision, _ = parts.optics(80)
    state[opened] = 1
    assert jobs()["vision"][1] == {"iris at machine"}
    state[vision] = 1
    state[opened] = 0
    assert set(jobs()) == {"power", "isolated", "fuse seated"}


def test_satisfied_wires(program):
    """No fuse removal or cutter expedition is needed for installed cables."""
    *_, state = program
    guards = {"global:174": 11, "global:175": 59, "parent:10": 13}
    state.update(guards)
    jobs = {
        k: needs
        for k, _, needs, _ in blind_suspended.repairs(
            Path("target/suspended.z3"),
            Path("target/release/invisisolver"),
            guards,
            state,
        )
    }
    assert jobs["reset"] == {"power", "transmitter"}
    assert not {"isolated", "cut cable", "wire:11", "wire:59"} & jobs.keys()

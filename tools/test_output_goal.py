"""Recover output conditions using only the story and supplied markers."""

from pathlib import Path
from types import SimpleNamespace

import pytest

from tools import location_ir, output_goal, plan_study


@pytest.fixture(scope="module", name="program")
def story_program(request):
    """Lift the indexed handlers used by the generic planner."""
    args = SimpleNamespace(
        story=Path(f"target/{request.param}.z3"),
        solver=Path("target/release/invisisolver"),
    )
    _, ir, index = location_ir.lift_handlers(args)
    return lambda marker: output_goal.recover(args, index, marker, ir)


@pytest.mark.parametrize("program", ["zork1"], indirect=True)
def test_commands(program):
    """Separate arrival output from a command triggered at the destination."""
    goal = program(plan_study.ENDINGS["zork1"][0])
    assert goal["status"] == "ready"
    assert goal["room"] == 244 and goal["commands"] == ["in", "w"]
    arrival = program("You are behind the white house.")
    assert arrival["status"] == "ready"
    assert arrival["room"] == 85 and not arrival["commands"]
    assert program("You are")["status"] == "ambiguous output"
    assert program("no-such-fragment")["status"] == "missing output"
    with pytest.raises(ValueError, match="empty"):
        program(" ")


@pytest.mark.parametrize("program", ["zork3"], indirect=True)
def test_arrival(program):
    """An unconditional arrival event needs no direction binding."""
    goal = program(plan_study.ENDINGS["zork3"][0])
    assert goal["status"] == "ready"
    assert goal["room"] == 46 and goal["guards"] == [] and not goal["commands"]


@pytest.mark.parametrize("program", ["planetfall"], indirect=True)
def test_guards(program):
    """Expose state requirements independently of event parameters."""
    goal = program(plan_study.ENDINGS["planetfall"][0])
    assert goal["status"] == "ready"
    assert goal["room"] == 190 and not goal["commands"]
    assert sorted(goal["guards"]) == sorted(
        (f"global:{slot}", [0], False) for slot in (55, 117, 59)
    )


@pytest.mark.parametrize("program", ["suspended"], indirect=True)
def test_opaque(program):
    """Keep disassembly evidence when lifting the handler fails."""
    goal = program(plan_study.ENDINGS["suspended"][0])
    assert goal["status"] == "unlifted output"
    assert goal["pc"] == 48140 and goal["reason"]

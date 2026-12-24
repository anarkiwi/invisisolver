"""Check inventory regression and concrete parser transfers against the VM."""

from argparse import Namespace
from pathlib import Path

from tools import location_ir, location_plan, story_deposit, story_score


def test_deposit():
    """Recover an intact trophy from its nest and place it behind a closed boundary."""
    args = Namespace(
        story=Path("target/zork1.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
        limit=10000,
    )
    compiler, arcs, _, ir = location_ir.compile_story(args)
    budget = story_score.budget(compiler.index, ir["grammar"], 244)
    deposits = list(story_deposit.arcs(compiler, ir, budget))
    assert {k for arc in deposits for k in arc.rule["effects"]} == {
        f"parent:{item}" for item in budget["items"]
    }
    table = location_plan.Table(
        arcs + deposits, compiler.initial, compiler.rooms, compiler.boundaries
    )
    result = location_ir.solve(
        args, compiler, table, None, [("parent:105", [197], True)]
    )
    replay = result["replay"]
    assert replay["status"] == "predicates reached"
    assert replay["commands"][-1] == "put egg in case"
    assert "open case" in replay["commands"]
    assert location_ir.observed(args, replay["commands"], 1)["parent:105"] == 197

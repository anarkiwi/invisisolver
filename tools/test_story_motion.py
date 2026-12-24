"""Verify grammar-bound movement and actor-relative acquisition in one replay."""

from argparse import Namespace
from pathlib import Path

from tools import location_ir, location_plan, story_motion, story_plan, story_win


def test_actor_moves():
    """Carry light through dark passages, enter water and retain both rewards."""
    args = Namespace(
        story=Path("target/zork3.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
    )
    compiler, arcs, _, ir = location_ir.compile_story(args)
    goal = {"gates": [{"equipment": [13, 90]}]}
    arcs.extend(story_motion.arcs(compiler, ir, arcs, goal))
    bound = story_plan.supported(compiler.initial, arcs, set())
    motions = list(
        story_motion.illuminated(
            compiler, ir, [a for a in bound if not a.cost or a.commands]
        )
    )
    table = location_plan.Table(
        motions, compiler.initial, compiler.rooms, compiler.boundaries
    )
    tests = [
        ("parent:90", [compiler.player], True),
        ("parent:13", [compiler.player], True),
    ]
    plan = table.solve(0, None, tests, 10000)
    steps = [table.arcs[i] for i in plan["path"]]
    commands = [cmd for step in steps for cmd in step.commands]
    assert (
        story_win.verify_prefix(args, compiler.initial, commands, tests) == "verified"
    )
    assert any("helper" in step.rule and step.target == 184 for step in steps)
    assert set(story_motion.risk_bits(compiler)) == {19}
    scan = compiler.index.functions[27612]
    for expr in scan["defs"].values():
        if expr["op"] == "attribute":
            expr["args"][1] = {"word": 18}
    assert not set(story_motion.risk_bits(compiler))
    assert list(story_motion.illuminated(compiler, ir, arcs)) == arcs

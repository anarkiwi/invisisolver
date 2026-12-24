"""Check callback composition against branch interference and native prompts."""

from argparse import Namespace
from pathlib import Path

from tools import location_ir, location_plan, story_effects, story_win


def test_composition():
    """A timer may read an enabling store and then restore its old value."""
    trigger = location_plan.Arc(1, 1, {"guards": [("mode", [0], True)]}, ("switch",))
    event = {
        "routine": 2,
        "guards": [("mode", [1], True)],
        "effects": {"mode": 0, "open": 1},
    }
    assert story_effects.compose(trigger, {}, event, "rest") is None
    assert story_effects.compose(trigger, {"mode": 2}, event, "rest") is None
    composed = story_effects.compose(trigger, {"mode": 1, "active": 1}, event, "rest")
    assert composed["effects"] == {"mode": 0, "active": 1, "open": 1}
    assert composed["guards"] == [("mode", [0], True)]
    assert story_effects.standby({"forms": []}) is None


def test_callbacks():
    """Reach both moving cabins independently from boot without command history."""
    args = Namespace(
        story=Path("target/planetfall.z3"),
        solver=Path("target/release/invisisolver"),
        seed=1,
        wait_limit=16,
        limit=10000,
        output=78302,
    )
    compiler, edges, boot, ir = location_ir.compile_story(args)
    edges.extend(location_ir.timed(args, compiler.index, boot, compiler.initial))
    goal = {"guards": [(f"global:{slot}", [0], False) for slot in (55, 117, 59)]}
    extra = list(story_effects.arcs(compiler, ir, edges, goal))
    controls = {arc.rule["position"]: arc for arc in extra if "position" in arc.rule}
    assert controls["global:158"].rule["distance"] == 24
    edges.extend(extra)
    table = location_plan.Table(
        edges, compiler.initial, compiler.rooms, compiler.boundaries
    )
    values, _ = story_win.reachable(table)
    table = story_win.expand_events(args, compiler, edges, table, values)
    values, _ = story_win.reachable(table)
    assert 190 in values["@room"]
    assert all(1 in values[key] for key, _, _ in goal["guards"])
    for room in (93, 234):
        plan = table.solve(0, room, [], args.limit)
        steps = [table.arcs[i] for i in plan["path"]]
        assert (
            story_effects.realize(Namespace(**(vars(args) | {"wait_limit": 0})), steps)
            is None
        )
        commands = story_effects.realize(args, steps)
        assert (
            location_ir.observed(args, commands, len(commands) + 1)["global:0"] == room
        )

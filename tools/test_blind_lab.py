"""Verify that the delivery schedule follows the story's branch conditions."""

from tools import (
    story_registration,
    finite_plan,
    location_events,
    location_ir,
    room_history,
)


def test_delivery():
    """Infer a timed item handoff and verify each controller transition."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story = args.target / "planetfall.z3"
    compiler, arcs, *_ = location_ir.compile_story(args)
    timers = {callback for _, callback, _ in location_events.triggers(compiler)}
    (goal,) = [
        row
        for row in compiler.rules
        if row.get("deltas")
        and row["routine"] in timers
        and any(
            k.startswith("parent:") and v in compiler.rooms
            for k, v in row["effects"].items()
        )
    ]
    (item,) = [
        int(k.split(":")[1])
        for k, v in goal["effects"].items()
        if k.startswith("parent:") and v in compiler.rooms
    ]
    plan = story_registration.recover(compiler, arcs, item)
    assert story_registration.recover(compiler, arcs, compiler.player) is None
    assert plan["room"] == plan["arrival"][f"parent:{item}"]
    assert plan["prerequisite"]["room"] != plan["room"]
    assert plan["entrance"]["callback"] != plan["callback"]
    assert plan["entrance"]["command"]
    tests = finite_plan.normalize(goal["guards"])
    (clock,) = tests.keys() & goal["deltas"].keys()
    (door,) = tests.keys() - {clock}
    states = {
        arc.commands[0]: arc.rule["effects"][door]
        for arc in arcs
        if arc.source == plan["room"]
        and door in arc.rule.get("effects", {})
        and arc.commands
    }
    state = {clock: compiler.initial[clock]}
    for cmd in plan["commands"][:-1]:
        if cmd != plan["observe"]:
            state[door] = states[cmd]
        (branch,) = [
            r
            for r in compiler.rules
            if r["routine"] == plan["callback"]
            and finite_plan.satisfies(finite_plan.normalize(r["guards"]), state)
        ]
        assert branch == goal or story_registration.safe(compiler, branch)
        state[clock] += branch["deltas"][clock]
    assert branch == goal

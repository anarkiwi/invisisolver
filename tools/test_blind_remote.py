"""Validate remote controls using only a lifted story and victory label."""

from tools import story_device, finite_plan, joint_slice, location_ir, room_history


def test_alternate_operand():
    """The alternate setting must enable its callback and allow joint disposal."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story = args.target / "planetfall.z3"
    compiler, arcs, _, ir = location_ir.compile_story(args)
    *_, report = joint_slice.derive_from(compiler, arcs, ir, 78302)
    plan = story_device.recover(compiler, arcs, report)
    assert plan["device"] == compiler.tree.parent[int(plan["installed"].split(":")[1])]
    assert plan["room"] in compiler.homes(plan["battery"])
    assert plan["release"] and plan["insert"] and plan["fire"]
    assert plan["destination"] != report["remote"][0]["room"]
    setting = next(a.rule["effects"] for a in arcs if a.commands == (plan["setting"],))
    _, helper = story_device.latch(compiler, plan, plan["helper"])
    assert finite_plan.Relation(helper).forward(setting)
    primary = report["remote"][0]["rows"]
    assert not any(setting.items() <= row["effects"].items() for row in primary)
    assert plan["effects"][f"parent:{plan['operand']}"] == 0
    assert plan["effects"][f"parent:{plan['device']}"] == 0
    heat = finite_plan.normalize([plan["heat"]])
    assert not finite_plan.satisfies(heat, compiler.initial)
    assert any(
        a.source == plan["destination"]
        and a.commands == (plan["finish"],)
        and not finite_plan.satisfies(
            finite_plan.Relation(a.rule).guards, compiler.initial
        )
        for a in arcs
    )

"""Bind repeated, selector-dependent transfers to the active VM request."""

from tools import location_plan, model, panel, recursive_coolant


def expand(compiler, ir, arcs, goal):
    """Replace unconditional counter decrements with matched production and delivery."""
    for test in goal["guards"]:
        cycle = recursive_coolant.recover(compiler, arcs, ir, test)
        if not cycle:
            continue
        counter = cycle["counter"]
        token = f"@matched:{counter}"
        compiler.initial[token] = 0
        transforms = [
            a
            for a in arcs
            if a.source == cycle["target"]
            and a.rule.get("deltas", {}).get(counter) == -1
            and a.rule["effects"].get(cycle["fluid"]) == 0
        ]
        if not transforms:
            continue
        cycle["before"] = {
            cycle[k]: compiler.initial[cycle[k]]
            for k in ("counter", "request", "actual", "fluid", "vessel")
        }
        goal.setdefault("cycles", []).append(cycle)
        for arc in transforms:
            rule = arc.rule
            rule["guards"] = [
                *rule["guards"],
                (token, [1], True),
                (counter, [0], False),
                (cycle["vessel"], [compiler.player], True),
            ]
            rule["effects"] = rule["effects"] | {token: 0}
            rule["delivery"] = cycle
        source = cycle["source"]
        row = {
            "guards": [
                (cycle["vessel"], [compiler.player], True),
                (counter, [0], False),
            ],
            "effects": {token: 1, cycle["fluid"]: int(cycle["vessel"].split(":")[1])},
            "production": cycle,
        }
        length = (
            len(cycle["prepare"])
            + len(cycle["collect"])
            + min(map(len, cycle["choices"].values()))
        )
        arcs.append(location_plan.Arc(source, source, row, (), length))


def execute(args, commands, arc):
    """Verify that each choice matches the current order before accepting a transfer."""
    cycle = arc.rule.get("production") or arc.rule["delivery"]

    def prompt():
        return cycle["before"] | {
            k: v
            for turn in panel.replay_trace(args.solver, args.story, args.seed, commands)
            for k, _, v in model.deltas(turn)
        }

    before = prompt()
    if "production" in arc.rule:
        commands.extend(recursive_coolant.produce(cycle, before))
        state = prompt()
    else:
        state = before
    box = int(cycle["vessel"].split(":")[1])
    if (
        state[cycle["fluid"]] != box
        or state[cycle["actual"]] != state[cycle["request"]]
        or state[cycle["vessel"]] != cycle["player"]
    ):
        raise ValueError("unmatched production")
    if "delivery" in arc.rule:
        commands.extend(cycle["deliver"])
        after = prompt()
        counter = cycle["counter"]
        if after[counter] != before[counter] - 1 or after[cycle["fluid"]]:
            raise ValueError("unconfirmed transfer")

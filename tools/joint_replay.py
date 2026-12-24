"""Validate automatically derived joint dependencies in an assisted itinerary."""

from functools import partial
import json
from pathlib import Path

from tools import (
    finite_plan,
    joint_inventory,
    joint_plan,
    joint_slice,
    model,
    room_history,
)


def prompt(args, compiler, commands):
    """Always start from boot and retain the entire history."""
    state = compiler.initial.copy()
    for turn in room_history.replay(args, commands):
        state.update((k, v) for k, _, v in model.deltas(turn))
    return state


def until(args, compiler, commands, guards):
    """Return the first prompt satisfying all guards simultaneously."""
    tests = finite_plan.normalize(guards)
    state = prompt(args, compiler, commands)
    if finite_plan.satisfies(tests, state):
        return []
    turns = room_history.replay(args, commands + ["wait"] * args.horizon)
    for i, turn in enumerate(turns[len(commands) + 1 :], 1):
        state.update((k, v) for k, _, v in model.deltas(turn))
        if finite_plan.satisfies(tests, state):
            return ["wait"] * i
    raise ValueError(("unobserved joint guards", guards))


def transfer(compiler, plan, args, prefix):
    """Require presence at each order, then confirm delivery."""
    out = []
    for guards, cmd in zip(plan["step_guards"], plan["commands"], strict=True):
        out.extend(until(args, compiler, prefix + out, guards))
        out.append(cmd)
    if prompt(args, compiler, prefix + out)[plan["field"]] != plan["value"]:
        raise ValueError("missing transfer")
    return out


def crossing(compiler, plan, args, prefix):
    """Check the coupled station and velocity effects in the same VM state."""
    state = prompt(args, compiler, prefix + plan["commands"])
    if not plan["effects"].items() <= state.items():
        raise ValueError("unconfirmed crossing")
    return plan["commands"]


def solve(compiler, site, goals, args, prefix):
    """Preserve previously established repairs while satisfying a new demand."""
    state = prompt(args, compiler, prefix)
    if "item" in site:
        site = joint_plan.pickup(compiler, state, site)
    tests = site.get("tests") or [site["test"]]
    tests = tests + [g for g in goals if finite_plan.matches(state[g[0]], g)]
    out = []
    for _ in range(args.horizon):
        if finite_plan.satisfies(finite_plan.normalize(tests), state):
            return out
        arc = joint_plan.regress(compiler, state, site, tests, args.limit)[0]
        out.extend(arc.commands)
        if "callback" in arc.rule:
            out.extend(until(args, compiler, prefix + out, tests))
        state = prompt(args, compiler, prefix + out)
        if (
            not arc.rule.get("helper")
            and not arc.rule["effects"].items() <= state.items()
        ):
            raise ValueError(("unconfirmed writes", arc.commands, arc.rule["effects"]))
    if not finite_plan.satisfies(finite_plan.normalize(tests), state):
        raise ValueError(("unconfirmed joint state", site["room"], out, tests))
    return out


def consume(compiler, pool, args, prefix):
    """Choose a remaining interchangeable operand at the actual prompt."""
    state = prompt(args, compiler, prefix)
    if finite_plan.satisfies(finite_plan.normalize(pool["guards"]), state):
        for item, commands in pool["choices"].items():
            key = f"parent:{item}"
            if state[key] == pool["parent"]:
                after = prompt(args, compiler, prefix + list(commands))
                if after[key] == after[pool["reset"]] == 0:
                    return commands
    raise ValueError("missing consumable or failed reset")


def windows(steps):
    """Remove the first dial setting and keep the assisted lab checkpoint."""
    from tools import planet_resources  # pylint: disable=import-outside-toplevel

    for room, cmd, event in planet_resources.strip(steps):
        if cmd == "turn dial to 1" or event and tuple(event) == planet_resources.LIGHT:
            continue
        if room == 108 and cmd == "open bio-lab door":
            yield 105, None, planet_resources.LIGHT
        if cmd and cmd.endswith(" goo"):
            cmd = "eat goo"
        yield room, cmd, event


def itinerary(compiler, report, steps):
    """Use fixture windows solely to select assisted and reconstructed segments."""
    from tools import planet_resources  # pylint: disable=import-outside-toplevel

    sites = {s["room"]: s for k in ("repairs", "pickups", "remote") for s in report[k]}
    routes = {c["motion"]["room"]: c["motion"] for c in report["cuts"] if c["motion"]}
    for room, cmd, event in windows(steps):
        if cmd and (pool := joint_inventory.match(compiler, report["pools"], cmd)):
            yield room, partial(consume, compiler, pool), None
        elif event and room in routes:
            yield room, partial(crossing, compiler, routes[room]), None
        elif event and room in sites:
            site = sites[room]
            for actor in site.get("actors", ()):
                yield actor["room"], partial(transfer, compiler, actor), None
            yield room, partial(solve, compiler, site, report["tests"]), None
        elif event and tuple(event) == planet_resources.LIGHT:
            yield room, partial(wait_for, compiler, event), None
        elif event and tuple(event) in planet_resources.PRODUCERS:
            raise ValueError(("missing IR producer", room))
        else:
            yield room, cmd, event


def wait_for(compiler, event, args, prefix):
    """Allow the retained checkpoint to hold on entry."""
    return until(args, compiler, prefix, [(event[0], [event[1]], True)])


def verify(args, analysis, steps):
    """Replay one path through the derived entrance and check independent victory."""
    return finish(args, analysis, list(itinerary(analysis[0], analysis[-1], steps)))


def finish(args, analysis, steps, construct=room_history.construct):
    """Check a supplied itinerary and the entrance in one VM history."""
    compiler, graph, terminal, report = analysis
    (entrance,) = report["entrances"]
    work = list(steps)
    work.append((entrance["room"], partial(solve, compiler, entrance, []), None))
    commands, rejected, _ = construct(args, graph, work)
    commands.extend(entrance["commands"])
    changes = room_history.confirm(args, commands, terminal, report["target"])
    return {
        "seed": args.seed,
        "commands": commands,
        "rejected": rejected,
        "changes": changes,
    }


def arguments(description, argv):
    """Share story and bounded replay options between dependency studies."""
    parser = room_history.parser_for(description)
    parser.add_argument("output", type=int)
    parser.add_argument("--fixture", type=Path)
    parser.add_argument("--limit", type=int, default=10000)
    args = parser.parse_args(argv)
    args.story = args.target / "planetfall.z3"
    return args


def main(argv=None):
    """Print the static slice and optionally check a private reconstruction."""
    args = arguments(__doc__, argv)
    analysis = joint_slice.derive(args)
    report = analysis[-1]
    if args.fixture:
        steps = json.loads(args.fixture.read_text(encoding="utf8"))
        report["replay"] = verify(args, analysis, steps)
    print(json.dumps(report))


if __name__ == "__main__":
    main()

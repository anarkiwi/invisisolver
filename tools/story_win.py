"""Search from a V3 story and a requested output, verifying witnesses in dfrotz."""

import argparse
from dataclasses import replace
import json
from pathlib import Path
import subprocess

from tools import (
    finite_plan,
    location_events,
    location_ir,
    location_plan,
    model,
    output_goal,
    panel,
    room_map,
    story_calls,
    story_cost,
    story_cycle,
    story_deposit,
    story_effects,
    story_ground,
    story_motion,
    story_inventory,
    story_plan,
    story_score,
    story_supplies,
    task_plan,
)


def score_exits(arcs, initial, budget):
    """Regress a maximum score into simultaneous deposits and one-time visits."""
    visits = {room: f"@visited:{room}" for room in budget["visits"]}
    initial.update({field: 0 for field in visits.values()})
    needs = [(f"parent:{item}", [budget["holder"]], True) for item in budget["items"]]
    needs.extend((field, [1], True) for field in visits.values())
    for i, arc in enumerate(arcs):
        rule = arc.rule
        if arc.target in visits and arc.target != arc.source:
            rule = dict(
                rule, effects={**rule.get("effects", {}), visits[arc.target]: 1}
            )
        guards = rule.get("guards", ())
        if "exit" in rule and any(
            k == budget["flag"] and (0 in vs) != pos for k, vs, pos in guards
        ):
            rule = dict(
                rule, guards=[g for g in guards if g[0] != budget["flag"]] + needs
            )
        if rule is not arc.rule:
            arcs[i] = replace(arc, rule=rule)


def constraints(compiler, ir, goal, arcs):
    """Expand recognized score exits and inventory-gated room transitions."""
    index = compiler.index
    try:
        budget = story_score.budget(index, ir["grammar"], goal["room"])
    except ValueError:
        budget = None
    if budget:
        goal["budget"] = budget
        arcs.extend(story_deposit.arcs(compiler, ir, budget))
        score_exits(arcs, compiler.initial, budget)
    routes = room_map.compile_graph(ir, index.roots, index.fields)
    gates = list(story_inventory.gates(ir, index.fields, routes, compiler.initial))
    for gate in gates:
        tests = [(f"parent:{i}", [gate["player"]], True) for i in gate["equipment"]]
        source, target = gate["source"], gate["target"]
        effects = {location_ir.HERE: target, compiler.actor: target}
        arcs.append(
            location_plan.Arc(
                source,
                target,
                {"guards": tests, "effects": effects},
                (gate["command"],),
            )
        )
    if gates:
        goal["gates"] = gates
    story_ground.created(compiler, ir, arcs, goal)
    arcs.extend(list(story_motion.arcs(compiler, ir, arcs, goal)))
    arcs.extend(list(story_effects.arcs(compiler, ir, arcs, goal)))
    story_cycle.expand(compiler, ir, arcs, goal)
    arcs[:] = story_motion.illuminated(compiler, ir, arcs)


def reachable(table):
    """Compute the relaxed fixpoint with room membership as an explicit guard."""
    rules = (
        dict(
            a.rule,
            guards=[*a.rule.get("guards", ()), ("@room", [a.source], True)],
            effects={**a.rule.get("effects", {}), "@room": a.target},
        )
        for a in table.arcs
    )
    return finite_plan.closure(table.initial | {"@room": 0}, rules)


def replay(args, commands):
    """Only accept the requested text in a fresh interpreter replay."""
    result = subprocess.run(
        [args.vm, "-m", "-p", "-w", "240", "-s", str(args.seed), args.story],
        text=True,
        input="\n".join(commands) + "\n",
        capture_output=True,
        timeout=60,
        check=True,
    )
    text = " ".join(result.stdout.split())
    return all(
        " ".join(marker.split()) in text for marker in (args.ending, *args.require)
    )


def witness(args, table, goal, start=0, history=()):
    """Regress simultaneous output guards, then test each bound final action."""
    plan = table.solve(start, goal["room"], goal["guards"], args.limit)
    result = {"status": plan["status"], "expanded": plan["expanded"]}
    if "path" not in plan:
        return result
    steps = [table.arcs[i] for i in plan["path"]]
    commands = story_effects.execute_plan(args, table, plan, history)
    if commands is None:
        return dict(result, status="callback incomplete")
    for action in goal["commands"] or [None]:
        inputs = commands + [action] if action else commands
        if replay(args, inputs):
            graph = task_plan.causal_order(steps)
            return dict(
                result,
                solved=True,
                commands=inputs,
                dependencies=list(graph.edges(data=True)),
                status="verified",
            )
    return dict(result, status="unverified output", candidate=commands)


def requirements(goal):
    """Collect concrete inventory subgoals for blocked terminal searches."""
    if budget := goal.get("budget"):
        for item in budget["items"]:
            yield f"parent:{item}", [budget["holder"]], True
        for room in budget["visits"]:
            yield f"@visited:{room}", [1], True
    for gate in goal.get("gates", ()):
        for item in gate["equipment"]:
            yield f"parent:{item}", [gate["player"]], True
    yield from goal["guards"]


def verify_prefix(args, initial, commands, tests):
    """Check custody at the last prompt and visits over the entire replay."""
    try:
        turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    except (ValueError, subprocess.CalledProcessError):
        return "invalid prompt history"
    state = initial.copy()
    for turn in turns:
        state.update((key, value) for key, _, value in model.deltas(turn))
        state[f"@visited:{state[location_ir.HERE]}"] = 1
    if not finite_plan.satisfies(finite_plan.normalize(tests), state):
        return "final guard mismatch"
    return "verified"


def checkpoints(args, table, goal, possible):
    """Regress a suffix from each confirmed transfer boundary."""
    result = {"checkpoints": []}
    for cycle in goal.get("cycles", ()):
        for phase, count, commands, state in story_effects.transfers(
            args, table, cycle
        ):
            result["checkpoints"].append(
                {"phase": phase, "remaining": count, "length": len(commands)}
            )
            result["transfer_prefix"] = commands
            if count or not finite_plan.matches(state[cycle["test"][0]], cycle["test"]):
                continue
            room = state[location_ir.HERE]
            suffix = table.estimate.resume(table, state, room)
            attempt = witness(args, suffix, goal, room, commands)
            if attempt.get("solved"):
                return result | attempt
            ordered = [cycle["test"], *(t for t in possible if t != cycle["test"])]
            return result | progress(args, suffix, ordered, room, commands)
    return result | progress(args, table, possible)


def progress(args, table, tests, start=0, history=()):
    """Verify feasible subsets together from boot, preserving all achieved tests."""
    achieved = []
    commands = []
    failures = []
    for test in tests:
        needs = achieved + [test]
        plan = table.solve(start, None, needs, args.limit)
        status = plan["status"]
        if "path" in plan:
            candidate = story_effects.execute_plan(args, table, plan, history)
            status = (
                verify_prefix(args, table.initial, candidate, needs)
                if candidate is not None
                else "callback incomplete"
            )
            if status == "verified":
                achieved.append(test)
                commands = candidate
                continue
        failures.append([test, status])
    return {"achieved": achieved, "prefix": commands, "failed": failures}


def restrict(table, enabled):
    """Remove producers disproved by the relaxed closure before regression."""
    keep = set(enabled)
    for mapping in (table.incoming, table.writers):
        for key, indices in mapping.items():
            mapping[key] = [i for i in indices if i in keep]


def expand_events(args, compiler, bound, table, values):
    """Observe callbacks only on reachable sides of blocked transitions."""
    index = compiler.index
    rooms = set()
    reached = values["@room"]
    for arc, rule in zip(table.arcs, table.rules):
        if arc.source not in reached or arc.target in reached:
            continue
        for key, test in rule.guards.items():
            if finite_plan.intersect(values[key], test):
                continue
            if any(
                label.startswith("callback:")
                for site, _ in index.writers[key]
                for label in index.roots[index.sites[site][0]]
            ):
                rooms.add(arc.source)
    events = [
        event
        for room in sorted(rooms)
        for event in location_events.events(args, table, room, compiler.actor)
    ]
    if events:
        return location_plan.Table(
            bound + events, compiler.initial, compiler.rooms, compiler.boundaries
        )
    return table


def search(args, compiler, arcs, goal):
    """Exclude unsupported operators and unreachable producers before regression."""
    excluded = set()
    bound = [
        arc
        for arc in story_plan.supported(compiler.initial, arcs, excluded)
        if arc.commands or not arc.cost or "production" in arc.rule
    ]
    table = location_plan.Table(
        bound, compiler.initial, compiler.rooms, compiler.boundaries
    )
    values, enabled = reachable(table)
    if args.wait_limit and goal["room"] not in values["@room"]:
        extended = expand_events(args, compiler, bound, table, values)
        if extended is not table:
            table = extended
            values, enabled = reachable(table)
    result = {
        "excluded": sorted(excluded),
        "reachable_rooms": len(values["@room"] - {0}),
    }
    enabled = sorted(story_cost.localize(table, enabled, values))
    result["arcs"] = len(enabled)
    restrict(table, enabled)
    for cycle in goal.get("cycles", ()):
        cycle["access"] = story_cost.custody(
            table, enabled, values, compiler.player, cycle["target"]
        )
    table.compiler = compiler
    table.supplies = getattr(compiler, "supplies", ())
    table.estimate = story_cost.Support(table, enabled, values)
    if goal["room"] in values["@room"]:
        result.update(witness(args, table, goal))
        if result.get("solved"):
            return result
    else:
        result["status"] = "room unreachable in relaxed model"
    possible = []
    result["unreachable"] = []
    for test in requirements(goal):
        if finite_plan.intersect(values[test[0]], test):
            possible.append(test)
        else:
            result["unreachable"].append(test)
    result.update(checkpoints(args, table, goal, possible))
    return result


def solve(args):
    """Compile without release selection, guides or stored command histories."""
    report = {"solved": False, "seed": args.seed, "ending": args.ending}
    try:
        compiler, arcs, boot, ir = location_ir.compile_story(args)
    except location_ir.ActorScopeError as exc:
        goal = output_goal.recover(args, exc.index, args.ending, exc.ir)
        if goal["status"] == "unlifted output":
            goal = story_calls.indexed(args, exc.index, goal)
        return dict(
            report, status="unsupported movement actors", actors=exc.actors, goal=goal
        )
    goal = output_goal.recover(args, compiler.index, args.ending, ir)
    report["goal"] = goal
    if goal["status"] != "ready":
        return dict(report, status=goal["status"])
    options = argparse.Namespace(**vars(args), output=goal["pc"])
    arcs.extend(location_ir.timed(options, compiler.index, boot, compiler.initial))
    constraints(compiler, ir, goal, arcs)
    if goal.get("cycles"):
        compiler.supplies = list(story_supplies.recovery(compiler, ir))
    report.update(search(args, compiler, arcs, goal))
    return report


def main(argv=None):
    """Read an explicit victory condition and return a verified result or blockers."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("--ending", required=True)
    parser.add_argument("--require", action="append", default=[])
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--wait-limit", type=int, default=16)
    parser.add_argument("--limit", type=int, default=10000)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    args = parser.parse_args(argv)
    if (
        not 0 < args.seed < 2**32
        or args.wait_limit < 0
        or args.limit < 1
        or not all(s.strip() for s in [args.ending, *args.require])
    ):
        parser.error("expected positive seed, positive limit and nonempty markers")
    print(json.dumps(solve(args)))


if __name__ == "__main__":
    main()

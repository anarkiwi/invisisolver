"""Root a recursive command graph in terminal and failure conditions."""

from collections import defaultdict
import json

from tools import (
    finite_plan,
    joint_slice,
    location_events,
    location_ir,
    location_plan,
    recursive_coolant,
    recursive_graph,
    recursive_hazards,
    recursive_replay,
    joint_replay,
)


def switches(compiler, arcs):
    """Associate reversible registered control changes with outbound guard sets."""
    exits = defaultdict(list)
    events = defaultdict(list)
    for arc in arcs:
        if arc.source != arc.target:
            exits[arc.source].append(arc)
    for row in compiler.rules:
        if not row.get("params") and not row.get("gaps") and not row.get("deltas"):
            events[row["routine"]].append(row)
    for trigger, callback, _ in location_events.triggers(compiler):
        for row in events[callback]:
            guards = trigger.rule["guards"] + row["guards"]
            rule = finite_plan.Relation({"guards": guards, "effects": row["effects"]})
            if not recursive_graph.possible(rule):
                continue
            for exit_arc in exits[trigger.source]:
                tests = exit_arc.rule["guards"]
                if toggle(rule, tests, compiler.actor):
                    yield {
                        "room": trigger.source,
                        "destination": exit_arc.target,
                        "tests": tests,
                        "commands": trigger.commands,
                        "guards": guards,
                        "effects": row["effects"],
                        "callback": callback,
                    }


def toggle(rule, tests, actor):
    """A switch changes a guarded field to its opposite and enables the exit."""
    changed = False
    for key, test in finite_plan.normalize(tests).items():
        if key == actor:
            continue
        if key not in rule.effects or not finite_plan.matches(rule.effects[key], test):
            return False
        if key in rule.guards and not finite_plan.matches(
            rule.effects[key], rule.guards[key]
        ):
            changed = True
    return changed


def macros(report):
    """Expose reconstructed producers, preserving the input room of each action."""
    for site in report["repairs"]:
        for actor in site["actors"]:
            yield {
                "room": actor["room"],
                "guards": actor["guards"],
                "effects": {actor["field"]: actor["value"]},
                "commands": actor["commands"],
            }
    for cut in report["cuts"]:
        if cut["motion"]:
            yield cut["motion"]
    for site in report["remote"] + report["entrances"]:
        for row in site["rows"]:
            if row.get("helper") or row.get("callback"):
                yield dict(row, room=site["room"])
    yield from report["switches"]


def binding(compiler, arcs, ir, report):
    """Bind additional alternatives before searching from the initial prompt."""
    report["hazards"] = recursive_hazards.recover(compiler, ir)
    report["switches"] = list(switches(compiler, arcs))
    report["cycles"] = [
        plan
        for test in report["tests"]
        if (plan := recursive_coolant.recover(compiler, arcs, ir, test))
    ]
    for action in macros(report):
        room = action["room"]
        commands = tuple(action["commands"])
        arcs.append(location_plan.Arc(room, room, action, commands, len(commands)))


def dependencies(compiler, table, report):
    """Connect exit, custody, event and survival predicates across room boundaries."""
    rows = list(recursive_graph.scoped(table.arcs))
    for cycle in report["cycles"]:
        rows.extend(recursive_coolant.dependencies(cycle))
    for pool in report["pools"]:
        for item, cmd in pool["choices"].items():
            key = f"parent:{item}"
            rows.append(
                {
                    "routine": pool["routine"],
                    "commands": cmd,
                    "guards": [*pool["guards"], [key, [pool["parent"]], True]],
                    "effects": {pool["reset"]: 0, key: 0},
                }
            )
    closure = recursive_graph.Closure(compiler.initial | {"@room": 0}, rows)
    victory = [*report["tests"], ["@room", [report["target"]], True]]
    survival = report["hazards"]
    result = closure.trace(
        victory, survival["goals"], [h["avoid"] for h in survival["hazards"]]
    )
    result["rooms"] = sorted(closure.domains["@room"] - {0})
    for i in result["unbound"]:
        fact = result["conditions"][i]
        fact["raw_writers"] = [
            site for site, _ in compiler.index.writers.get(fact["test"][0], ())
        ]
    return result


def bootstrap(args, compiler, arcs):
    """Observe initial blocked exits without retrying every registered command."""
    table = location_plan.Table(
        arcs, compiler.initial, compiler.rooms, compiler.boundaries
    )
    if not args.wait_limit:
        return table
    frontier = location_ir.frontier(table, compiler)
    events = [
        e
        for room in sorted({b["from"] for b in frontier["blocked"]})
        for e in location_events.events(args, table, room, compiler.actor)
    ]
    return (
        location_plan.Table(
            arcs + events, compiler.initial, compiler.rooms, compiler.boundaries
        )
        if events
        else table
    )


def analyze(args):
    """Build all story evidence before an optional held-out evaluation."""
    compiler, arcs, boot, ir = location_ir.compile_story(args)
    analysis = joint_slice.derive_from(compiler, arcs, ir, args.output)
    report = analysis[-1]
    binding(compiler, arcs, ir, report)
    arcs.extend(location_ir.timed(args, compiler.index, boot, compiler.initial))
    table = bootstrap(args, compiler, arcs)
    report["frontier"] = location_ir.frontier(table, compiler)
    report["dependencies"] = dependencies(compiler, table, report)
    report["access"] = [
        dict(x.rule, room=x.source, commands=x.commands)
        for x in arcs
        if x.source == x.target
        and x.commands
        and any(g[0].startswith("access:") for g in x.rule["guards"])
    ]
    return analysis, table


def main(argv=None):
    """Attempt joint regression before opening any assisted itinerary."""
    args = joint_replay.arguments(__doc__, argv)
    args.wait_limit = args.horizon
    analysis, table = analyze(args)
    report = analysis[-1]
    report["search"] = location_ir.solve(
        args, analysis[0], table, report["target"], report["tests"]
    )
    if args.fixture:
        steps = json.loads(args.fixture.read_text(encoding="utf8"))
        report["assisted"] = recursive_replay.evaluate(args, analysis, steps)
    print(json.dumps(report))


if __name__ == "__main__":
    main()

"""Compile a partial order across guarded cuts of the room graph."""

from collections import defaultdict
from functools import partial

import networkx as nx

from tools import (
    finite_plan,
    joint_replay,
    joint_slice,
    recursive_replay,
    recursive_search,
    room_history,
    story_access,
    story_device,
    story_passage,
    story_registration,
    story_resets,
    story_session,
    task_plan,
)


def region(site, cuts):
    """Identify movement controllers separating an objective from boot."""
    return frozenset(
        c["motion"]["position"]
        for c in cuts
        if c["motion"] and site in c["required_for"]
    )


def controls(access, report):
    """Index guarded exits by the objectives disconnected when the exit is removed."""
    gates = {}
    for switch in dict(story_access.switches(access, report)).values():
        for room in switch["goals"]:
            gates[room] = switch
    return gates


def solve_local(run, site):
    """Discharge external action requirements before regressing the local guards."""
    for transfer in site.get("actors", ()):
        run.walk(transfer["room"])
        run.issue(
            *joint_replay.transfer(run.compiler, transfer, run.args, run.commands)
        )
    run.solve(site)
    used = {i for row in site["rows"] for i in row.get("binding", ())}
    if used:
        run.transfer("drop", used)


def reset(run, plans, retired):
    """Select reachable counter resets and carry the portable alternative onward."""
    portable = plans["water"]

    def distance(plan):
        stops = [run.room, plan["room"]]
        if portable:
            stops.append(portable["room"])
        return sum(
            len(room_history.itinerary(run.graph, a, b, set()))
            for a, b in zip(stops, stops[1:])
        )

    if plans["sleep"]:
        plan = min(plans["sleep"], key=distance)
        run.walk(plan["room"])
        action = story_resets.rest(run.args, run.compiler, plan, run.commands)
        if not action:
            raise ValueError("counter reset unavailable")
        run.issue(*action)
    for pool in run.report["pools"]:
        story_session.eat(run, pool)
        if portable and pool["reset"] == portable["reset"][0]:
            retired.add(pool["parent"])
    run.transfer("drop", retired)
    if portable:
        run.walk(portable["room"])
        run.issue(portable["take"], portable["unlock"])
        run.walk(portable["source"])
        run.issue(*portable["load"])
        run.require([[f"parent:{portable['liquid']}", [portable["container"]], True]])
        run.transfer("drop", {portable["card"]})


def repeat(run, cycle, gate, plans):
    """Synchronize a variable-length transfer with enabled counter resets."""
    retired = {int(cycle["vessel"].split(":")[1])}
    if gate:
        retired.add(gate["key"])
    pending = bool(plans["sleep"] or plans["water"])
    for _ in range(run.state()[cycle["counter"]]):
        for room in (cycle["source"], cycle["target"]):
            if gate and room == cycle["target"]:
                run.ride(gate)
            run.walk(room)
            run.issue(
                *recursive_replay.dose(
                    run.compiler, cycle, room, run.args, run.commands
                )
            )
        if gate:
            run.ride(gate, reverse=True)
        state = run.state()
        if pending and any(
            finite_plan.satisfies(finite_plan.normalize(p["guards"]), state)
            for p in plans["sleep"]
        ):
            reset(run, plans, retired.copy() if not state[cycle["counter"]] else set())
            pending = False
    run.require([cycle["test"]])
    if pending:
        reset(run, plans, retired)
    else:
        state = run.state()
        run.transfer(
            "drop", {i for i in retired if state[f"parent:{i}"] == run.compiler.player}
        )


def cross(run, motion, gate, portable):
    """Use live position and custody to discharge a transport boundary."""
    if gate:
        run.ride(gate)
        run.transfer("drop", {gate["key"]})
    run.walk(motion["room"])
    run.issue(*joint_replay.crossing(run.compiler, motion, run.args, run.commands))
    retired = set(story_access.carried(motion["guards"], run.compiler.player))
    if portable and not finite_plan.satisfies(
        finite_plan.normalize([portable["reset"]]), run.state()
    ):
        run.issue(*portable["drink"])
        run.require([portable["reset"]])
        retired.add(portable["container"])
    run.transfer("drop", retired)


def collect(run, items, release):
    """Batch loads by pickup location and clear incompatible installed components."""
    by_room = defaultdict(set)
    for item in sorted(items):
        (home,) = run.compiler.homes(item)
        by_room[home].add(item)
    for room, group in by_room.items():
        run.walk(room)
        run.transfer("get", group)
        run.require([story_session.held(i, run.compiler.player) for i in group])
        for i in sorted(group & release.keys()):
            run.issue(release[i])


def finish(run, entrance):
    """Enforce all exit predicates together at the final prompt."""
    story_passage.return_path(run, entrance["room"])
    run.solve(entrance)
    run.issue(*entrance["commands"])


def activate(run, activation, key):
    """Obtain the shared credential before triggering the mobile actor."""
    room, commands = activation
    run.achieve(room, [story_session.held(key, run.compiler.player)])
    run.issue(*commands)


def reserve(run, boot, keys, home):
    """Cache a consumable container when it conflicts with a prerequisite."""
    (pool,) = run.report["pools"]
    story_access.provision(run.access, boot, pool["parent"], keys, home)
    run.steps(run.access.steps)
    story_session.eat(run, pool)


def protect(run, graph, acquire, event):
    """Order consumers before any action that destroys their actor."""
    for repair in run.report["repairs"]:
        for transfer in repair["actors"]:
            key = f"parent:{transfer['actor']}"
            if event["arrival"].get(key) == 0:
                graph.add_edge(repair["test"][0], acquire, protects=key)


def remote_jobs(run, arcs, graph, freight):
    """Connect nonlocal exit writers to their entry guards and destructible actors."""
    release = {}
    for site in run.report["remote"]:
        tool = story_device.recover(run.compiler, arcs, {"remote": [site]})
        ((edge, item),) = story_passage.portal(run.access, arcs, site["room"])
        event = story_registration.recover(run.compiler, arcs, item)
        if not event:
            raise ValueError("missing registration")
        acquire = f"parent:{item}"
        graph.add_node(
            acquire, operation=partial(story_passage.obtain, run, event, item)
        )
        protect(run, graph, acquire, event)
        target = site["test"][0]
        operation = {"portal": edge, "device": tool, "remote": site}
        graph.add_node(target, operation=partial(story_passage.operate, run, operation))
        graph.add_edge(acquire, target)
        escape = tool["heat"][0]
        graph.add_node(escape, operation=partial(story_passage.clear, run, tool))
        graph.add_edge(target, escape)
        freight.add(tool["device"])
        release[tool["device"]] = tool["release"]
    return release


def providers(run, arcs, graph, gates, keys):
    """Bind acquired inputs to handlers producing credentials or activating actors."""
    for site in run.report["repairs"]:
        for request in site["actors"]:
            gate = gates[site["room"]]
            actor = request["actor"]
            action = story_session.recruit(run.compiler, arcs, actor, gate["key"])
            name = f"actor:{actor}"
            graph.add_node(name, operation=partial(activate, run, action, gate["key"]))
            graph.add_edge(name, site["test"][0])
    for site in run.report["pickups"]:
        if site["item"] not in keys:
            graph.add_node(site["test"][0], operation=partial(run.solve, site))


def cycles(run, graph, gates, plans):
    """Separate source-side storage needs from guarded round trips."""
    keys = set()
    if plans["water"]:
        keys.add(plans["water"]["card"])
    for cycle in run.report["cycles"]:
        gate = gates.get(cycle["target"])
        if gate:
            keys.add(gate["key"])
        vessel = cycle["vessel"]
        (home,) = run.compiler.homes(int(vessel.split(":")[1]))
        graph.add_node(
            vessel,
            operation=partial(
                run.achieve, home, [[vessel, [run.compiler.player], True]]
            ),
        )
        test = cycle["test"][0]
        graph.add_node(test, operation=partial(repeat, run, cycle, gate, plans))
        graph.add_edge(vessel, test)
    return keys


def schedule(run, arcs, boot):
    """Derive precedence from separated regions, consumed tools and lost actors."""
    report = run.report
    graph = nx.DiGraph()
    gates = controls(run.access, report)
    plans = story_resets.recover(run.compiler, arcs, report)
    keys = cycles(run, graph, gates, plans)
    for cut in report["cuts"]:
        if cut["motion"]:
            keys.update(
                story_access.carried(cut["motion"]["guards"], run.compiler.player)
            )
    providers(run, arcs, graph, gates, keys)
    for site in report["repairs"]:
        name = site["test"][0]
        if name not in graph or "operation" not in graph.nodes[name]:
            graph.add_node(name, operation=partial(solve_local, run, site))
    for cut in report["cuts"]:
        if cut["motion"]:
            partition(run, arcs, graph, cut, plans)
    if report["pools"]:
        homes = [
            room
            for cycle in report["cycles"]
            for room in run.compiler.homes(int(cycle["vessel"][7:]))
        ]
        starts = [name for name, d in graph.in_degree if not d]
        graph.add_node(
            "reserve",
            operation=partial(reserve, run, boot, keys, next(iter(homes), boot.target)),
        )
        graph.add_edges_from(("reserve", name) for name in starts)
    (entrance,) = report["entrances"]
    ends = [name for name, d in graph.out_degree if not d]
    graph.add_node("exit", operation=partial(finish, run, entrance))
    graph.add_edges_from((name, "exit") for name in ends)
    return graph


def partition(run, arcs, graph, cut, plans):
    """Close dependencies before moving cargo beyond a movement cut."""
    motion = cut["motion"]
    position = motion["position"]
    far = [s for s in run.report["repairs"] if position in region(s["room"], [cut])]
    freight = {row["binding"][1] for s in far for row in s["rows"] if "binding" in row}
    beyond = {s["test"][0] for s in far}
    before = set(graph) - beyond
    if run.report["target"] in cut["required_for"]:
        release = remote_jobs(run, arcs, graph, freight)
        beyond.update(set(graph) - before)
    else:
        release = {}
    load = f"load:{position}"
    graph.add_node(load, operation=partial(collect, run, freight, release))
    graph.add_edges_from((name, load) for name in sorted(before))
    gates = controls(run.access, run.report)
    gate = next((gates[r] for r in cut["required_for"] if r in gates), None)
    graph.add_node(
        position, operation=partial(cross, run, motion, gate, plans["water"])
    )
    graph.add_edge(load, position)
    graph.add_edges_from((position, name) for name in sorted(beyond))


def execute(args, analysis, arcs, table):
    """Dispatch ready jobs and keep their actual command boundaries."""
    compiler, graph, _, report = analysis
    access = story_access.Access(compiler, graph, arcs)
    boot = story_access.landing(table, report)
    run = story_session.Run(args, analysis, access, boot)
    jobs = schedule(run, arcs, boot)

    def step(_name, operation):
        operation()
        return True

    result = {}
    levels = {
        node: i
        for i, group in enumerate(nx.topological_generations(jobs))
        for node in group
    }
    task_plan.execute(
        jobs, run, step, priority=lambda name, *_: levels[name], report=result
    )
    return dict(result, commands=run.commands)


def solve(args, compiler, arcs, ir):
    """Model guarded cuts directly from a terminal handler and the story image."""
    analysis = joint_slice.derive_from(compiler, arcs, ir, args.output)
    report = analysis[-1]
    if not any(cut["motion"] for cut in report["cuts"]):
        return None
    recursive_search.binding(compiler, arcs, ir, report)
    args.horizon = args.wait_limit
    args.target = args.story.parent
    table = recursive_search.bootstrap(args, compiler, arcs)
    return execute(args, analysis, arcs, table)

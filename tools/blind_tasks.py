"""Ground transport, survival and repair tasks from the terminal slice."""

from collections import defaultdict

from tools import (
    blind_access,
    blind_survival,
    finite_plan,
    joint_replay,
    location_events,
    recursive_replay,
    room_history,
)


def held(item, player):
    """Require direct possession of an operand."""
    return [f"parent:{item}", [player], True]


def recruit(compiler, arcs, actor, key):
    """Join a dormant actor's reward to a callback that can move the actor."""
    (room,) = compiler.homes(actor)
    field = f"parent:{key}"
    handlers = {
        a.rule["routine"]
        for a in arcs
        if a.source == room and a.rule.get("effects", {}).get(field) == compiler.player
    }
    commands = {
        arc.commands
        for arc, _, writes in location_events.triggers(compiler)
        if arc.source == room
        and arc.rule["routine"] in handlers
        and f"parent:{actor}" in writes
        and finite_plan.satisfies(
            finite_plan.normalize(arc.rule["guards"]), compiler.initial
        )
    }
    (activation,) = commands
    return room, activation


def assist(run, task):
    """Acquire the exit control operand before changing the actor's state."""
    room, activation = task["recruit"]
    run.achieve(room, [held(task["transport"]["key"], run.compiler.player)])
    run.issue(*activation)


def eat(run, pool):
    """Use an arbitrary accessible member of the discovered reset class."""
    if finite_plan.satisfies(finite_plan.normalize(pool["guards"]), run.state()):
        run.issue(*joint_replay.consume(run.compiler, pool, run.args, run.commands))


def supply(run, task):
    """Schedule transfer inputs at their homes before starting the repeated goal."""
    cycle = task["cycle"]
    (room,) = run.compiler.homes(int(cycle["vessel"][7:]))
    run.achieve(room, [[cycle["vessel"], [run.compiler.player], True]])
    assist(run, task)
    for pickup in task["pickups"]:
        run.solve(pickup)


def provision(run, task):
    """Solve the most restrictive storage requests before loading other gear."""
    credentials = task["credentials"]
    pool = task["pool"]
    access = run.access
    vessel = int(task["cycle"]["vessel"][7:])
    (home,) = run.compiler.homes(vessel)
    blind_access.provision(access, task["boot"], pool["parent"], credentials, home)
    run.steps(access.steps)
    eat(run, pool)


def rest(run, task, retired):
    """Choose an accessible resting place minimizing travel to the portable reset."""
    water = task["water"]

    def distance(plan):
        room = plan["room"]
        return (
            sum(
                len(room_history.itinerary(run.graph, u, v, set()))
                for u, v in [(run.room, room), (room, water["room"])]
            ),
            room,
        )

    plan = min(task["sleep"], key=distance)
    run.walk(plan["room"])
    inputs = blind_survival.rest(run.args, run.compiler, plan, run.commands)
    if not inputs:
        raise ValueError("unreachable fatigue reset")
    run.issue(*inputs)
    eat(run, task["pool"])
    run.transfer("drop", retired | {task["pool"]["parent"]})
    run.walk(water["room"])
    run.issue(water["take"], water["unlock"])
    run.walk(water["source"])
    run.issue(*water["load"])
    run.require([[f"parent:{water['liquid']}", [water["container"]], True]])
    run.transfer("drop", {water["card"]})


def deliver(run, task):
    """Use the live dose count and interrupt the loop when rest becomes available."""
    cycle, switch = task["cycle"], task["service"]
    retired = {int(cycle["vessel"][7:]), switch["key"]}
    rested = False
    for _ in range(run.state()[cycle["counter"]]):
        for room in (cycle["source"], cycle["target"]):
            if room == cycle["target"]:
                run.ride(switch)
            run.walk(room)
            run.issue(
                *recursive_replay.dose(
                    run.compiler, cycle, room, run.args, run.commands
                )
            )
        run.ride(switch, reverse=True)
        state = run.state()
        if not rested and finite_plan.satisfies(
            finite_plan.normalize(task["sleep"][0]["guards"]), state
        ):
            rest(run, task, retired if not state[cycle["counter"]] else set())
            rested = True
    run.require([cycle["test"]])
    if not rested:
        rest(run, task, retired)
    elif any(run.state()[f"parent:{item}"] == run.compiler.player for item in retired):
        run.transfer("drop", retired)


def freight(task):
    """Group direct tools by source and defer loading until their last departure."""
    for site in task["repairs"]:
        for row in site["rows"]:
            if "binding" in row:
                yield row["binding"][1]
    yield task["device"]["device"]


def depart(run, task):
    """Close the departure-side inventory before the long-distance crossing."""
    homes = defaultdict(set)
    for item in set(freight(task)):
        (home,) = run.compiler.homes(item)
        homes[home].add(item)
    for room, items in homes.items():
        run.walk(room)
        run.transfer("get", items)
        run.require([held(item, run.compiler.player) for item in items])
        if task["device"]["device"] in items:
            run.issue(task["device"]["release"])
    switch = task["transport"]
    run.ride(switch)
    run.transfer("drop", {switch["key"]})
    motion = task["motion"]
    run.walk(motion["room"])
    run.issue(*joint_replay.crossing(run.compiler, motion, run.args, run.commands))
    retired = set(blind_access.carried(motion["guards"], run.compiler.player))
    water = task["water"]
    if not finite_plan.satisfies(finite_plan.normalize([water["reset"]]), run.state()):
        run.issue(*water["drink"])
        run.require([water["reset"]])
        retired.add(water["container"])
    run.transfer("drop", retired)


def repair(run, site):
    """Respect actor presence and release extraction tools once the repair holds."""
    for plan in site["actors"]:
        run.walk(plan["room"])
        run.issue(*joint_replay.transfer(run.compiler, plan, run.args, run.commands))
    run.solve(site)
    retired = {item for row in site["rows"] for item in row.get("binding", ())}
    run.transfer("drop", retired)

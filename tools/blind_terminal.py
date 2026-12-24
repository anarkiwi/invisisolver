"""Enter disconnected goal regions and escape through a guarded redirect."""

import networkx as nx

from tools import blind_access, finite_plan, room_history


def portal(access, arcs, target):
    """Find a credential-gated command entering the remote objective component."""
    net = nx.DiGraph(
        (e["object"], e["to"]) for e in access.graph["edges"] if "directions" in e
    )
    region = nx.ancestors(net, target) | {target}
    for arc in arcs:
        if (
            arc.source
            and arc.source not in region
            and arc.target in region
            and arc.commands
        ):
            for item in blind_access.credentials(access, (arc.source, arc.target)):
                yield arc, item


def passage(run, source, target):
    """Qualify shared doors by the destination guard's object identity."""
    tests = run.access.exits[source, target]
    for field, values, positive in tests:
        if not field.startswith("attribute:") or not positive:
            continue
        obj = int(field.split(":")[1])
        lex = run.compiler.lexicon
        if obj not in run.compiler.doors or not lex[2].get(obj):
            continue
        for row in run.access.local[source]:
            if row["effects"].get(field) in values:
                verb = row["commands"][0].split()[0]
                run.walk(source)
                if run.state()[field] not in values:
                    run.issue(" ".join([verb, lex[2][obj][0], lex[1][obj][0]]))
                    run.require(tests)
                return
    run.achieve(source, tests)


def guarded_walk(run, dest):
    """Satisfy each local door guard before leaving its source."""
    source = run.room
    for _, target in room_history.itinerary(run.graph, source, dest, set()):
        tests = run.access.exits.get((source, target), ())
        if any(k.startswith("attribute:") for k, _, _ in tests):
            passage(run, source, target)
        source = target
    run.walk(dest)


def obtain(run, lab, item):
    """Require the actor's entry cue and the simultaneous start conditions."""
    cue = lab["prerequisite"]
    run.walk(cue["room"])
    run.wait([cue["test"]])
    door = lab["entrance"]
    run.walk(door["room"])
    run.issue(door["command"])
    run.walk(lab["room"])
    run.issue(lab["observe"])
    run.wait(lab["guards"])
    run.issue(*lab["commands"])
    run.require([[f"parent:{item}", [run.compiler.player], True]])


def operate(run, task):
    """Install the compatible power source before crossing the portal."""
    device = task["device"]
    guarded_walk(run, device["room"])
    run.issue(device["insert"])
    run.require([[f"parent:{device['battery']}", [device["device"]], True]])
    arc = task["portal"]
    run.achieve(arc.source, arc.rule["guards"])
    run.issue(*arc.commands)
    run.require([["global:0", [arc.target], True]])
    run.room = arc.target
    run.solve(task["remote"])


def clear(run, device):
    """Stop at the first heat guard that allows disposal of the tool."""
    run.issue(device["setting"])
    run.walk(device["destination"])
    field, values, positive = device["heat"]
    tests = finite_plan.normalize([[field, values, positive]])
    state = run.state()
    while not finite_plan.satisfies(tests, state):
        run.issue(device["fire"])
        after = run.state()
        if after[field] <= state[field]:
            raise ValueError("no heating progress")
        state = after
    run.issue(device["finish"])
    run.require([[k, [v], True] for k, v in device["effects"].items()])


def redirect(run):
    """Resolve the actual return destination from live conditional writes."""
    state = run.state()
    for edge in run.graph["edges"]:
        if edge["kind"] != "redirect":
            continue
        if any(
            x.get("to") == edge["object"] and x["object"] == run.room
            for x in run.graph["edges"]
        ):
            checks = [g for g in edge["guards"] if g.get("op") == "zero"]
            if checks and all((state[g["field"]] == 0) == g["truth"] for g in checks):
                return edge["to"]
    raise ValueError("no enabled return redirect")


def threats(compiler, report, room):
    """Find destructive handlers registered on arrival at the destination."""
    for hazard in report["hazards"]["hazards"]:
        roots = compiler.index.roots[hazard["routine"]]
        if any(k.startswith(f"property:{room}:") for k in roots):
            yield hazard


def protections(compiler, rows, hazards):
    """Bind hazard escapes and related room switches to positive local writers."""
    flags = set()
    equipment = set()
    for hazard in hazards:
        for field, values, positive in hazard["avoid"]:
            if not positive and values == [0] and field.startswith("attribute:"):
                equipment.add(field)
        fn = compiler.index.functions[hazard["routine"]]
        for expr in fn["defs"].values():
            if expr["op"] == "zero" and "global" in expr["args"][0]:
                flags.add("global:" + str(expr["args"][0]["global"]["slot"]))
    for field in sorted(equipment) + sorted(flags, reverse=True):
        for row in rows:
            if row["effects"].get(field):
                yield field, row
                break


def return_path(run, dest):
    """Conjoin passage requirements with the next room's survival conditions."""
    run.walk(redirect(run))
    source = run.room
    for _, target in room_history.itinerary(run.graph, source, dest, set()):
        hazards = list(threats(run.compiler, run.report, target))
        rows = run.access.local[source]
        for field, row in protections(run.compiler, rows, hazards):
            run.walk(source)
            if field.startswith("attribute:"):
                item = int(field.split(":")[1])
                holder = run.compiler.tree.parent[item]
                run.achieve(source, run.compiler.boundaries[holder])
            run.issue(*row["commands"])
            run.require([[field, [0], False]])
        tests = run.access.exits.get((source, target), ())
        if any(k.startswith("attribute:") for k, _, _ in tests):
            passage(run, source, target)
        source = target
    run.walk(dest)

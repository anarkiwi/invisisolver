"""Regress a count-down repair through property-selected fluid transfers."""

from tools import finite_plan, location_ir, puzzle_ir, transitions


def requests(fn, row):
    """Recover the equality guarding a counter-indexed request update."""
    for effect in fn["effects"]:
        request = transitions.location(effect)
        if request not in row["effects"] or effect["pc"] not in row["gaps"]:
            continue
        lookup = fn["defs"].get(str(effect["args"][0].get("ref")), {})
        if lookup.get("op") != "word_at":
            continue
        counter = transitions.source(fn, lookup["args"][1])
        if row.get("deltas", {}).get(counter) != -1:
            continue
        if [counter, [1], True] not in row["guards"]:
            continue
        for guard, truth in puzzle_ir.guards(fn, effect):
            if truth and guard["op"] == "eq_any" and len(guard["args"]) == 2:
                fields = {transitions.source(fn, a) for a in guard["args"]}
                if request in fields and None not in fields and len(fields) == 2:
                    yield counter, request, (fields - {request}).pop()


def selectors(compiler, row, actual):
    """Require that the same branch fills a container and stores a control property."""
    fn = compiler.index.functions[row["routine"]]
    path = fn["guards"][str(row["pc"])]
    for effect in fn["effects"]:
        if (
            transitions.location(effect) != actual
            or fn["guards"][str(effect["pc"])] != path
        ):
            continue
        expr = fn["defs"].get(str(effect["args"][0].get("ref")), {})
        if expr.get("op") == "property":
            obj, prop = expr["args"]
            if compiler.roles.get(transitions.source(fn, obj)) == "direct":
                yield prop["word"]


def filling(compiler, local, fluid, actual):
    """Group alternative controls by their simultaneous vessel and selector writes."""
    controls = {}
    for arc in local:
        row = arc.rule
        box = row.get("effects", {}).get(fluid)
        if not box:
            continue
        direct = location_ir.positive(finite_plan.Relation(row), "direct")
        if len(direct) != 1:
            continue
        for prop in selectors(compiler, row, actual):
            value = compiler.initial.get(f"property:{direct[0]}:{prop}")
            if value is not None:
                controls.setdefault((box, row["routine"], prop), {})[value] = list(
                    arc.commands
                )
    return controls


def workstation(compiler, local, fluid, actual):
    """Join the container placement, filling controls and generic collection."""
    for (box, root, prop), choices in filling(compiler, local, fluid, actual).items():
        vessel = f"parent:{box}"
        guards = {
            k
            for a in local
            if a.rule.get("routine") == root
            and a.rule.get("effects", {}).get(fluid) == box
            for k, vs, pos in a.rule["guards"]
            if pos and vs == [box]
        }
        setup = {
            a.commands
            for a in local
            if a.rule["effects"].get(vessel) == a.source
            and any(a.rule["effects"].get(k) == box for k in guards)
        }
        pickup = {
            a.commands
            for a in local
            if a.rule["effects"].get(vessel) == compiler.player
            and set(a.rule.get("actions", ())) & compiler.take
        }
        if len(setup) == len(pickup) == 1:
            yield {
                "source": local[0].source,
                "vessel": vessel,
                "selector_property": prop,
                "prepare": list(setup.pop()),
                "collect": list(pickup.pop()),
                "choices": choices,
            }


def recover(compiler, arcs, ir, test):
    """Link a terminal producer to its repeated upstream production cycle."""
    direct = {
        f["action"]
        for f in ir["grammar"]["forms"]
        if not f["preaction"] and f["arity"] == 2
    }
    rooms = {}
    for arc in arcs:
        if arc.source == arc.target and arc.commands:
            rooms.setdefault(arc.source, []).append(arc)
    for arc in arcs:
        row = arc.rule
        value = row.get("effects", {}).get(test[0])
        if value is None or not arc.commands or not finite_plan.matches(value, test):
            continue
        if not direct.intersection(
            location_ir.positive(finite_plan.Relation(row), "action")
        ):
            continue
        fields = [
            k for k, v in row["effects"].items() if k.startswith("parent:") and v == 0
        ]
        if len(fields) != 1:
            continue
        for counter, request, actual in requests(
            compiler.index.functions[row["routine"]], row
        ):
            for local in rooms.values():
                for station in workstation(compiler, local, fields[0], actual):
                    return dict(
                        station,
                        counter=counter,
                        request=request,
                        actual=actual,
                        fluid=fields[0],
                        target=arc.source,
                        player=compiler.player,
                        test=test,
                        completed=value,
                        deliver=list(arc.commands),
                    )
    return None


def produce(plan, state):
    """Read the active request at the production prompt."""
    value = state[plan["request"]]
    choice = plan["choices"].get(value) or plan["choices"].get(str(value))
    if (
        not choice
        or not state[plan["counter"]]
        or state[plan["vessel"]] != plan["player"]
    ):
        raise ValueError("missing request, dose or vessel")
    return plan["prepare"] + choice + plan["collect"]


def dependencies(plan):
    """Project matching requests and final versus intermediate deliveries."""
    vessel = plan["vessel"]
    box = int(vessel.split(":")[1])
    counter = plan["counter"]
    for value, choice in plan["choices"].items():
        guards = [
            [vessel, [plan["player"]], True],
            [plan["request"], [int(value)], True],
            [counter, [0], False],
        ]
        fill = {plan["fluid"]: box, plan["actual"]: int(value)}
        yield {
            "guards": guards + [["@room", [plan["source"]], True]],
            "effects": fill,
            "commands": plan["prepare"] + choice + plan["collect"],
        }
        match = (
            guards
            + [[k, [v], True] for k, v in fill.items()]
            + [["@room", [plan["target"]], True]]
        )
        for last in (True, False):
            effects = {plan["fluid"]: 0}
            if last:
                effects[plan["test"][0]] = plan["completed"]
            yield {
                "guards": match + [[counter, [1], last]],
                "effects": effects,
                "deltas": {counter: -1},
                "commands": plan["deliver"],
            }

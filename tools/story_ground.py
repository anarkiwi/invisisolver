"""Ground handler effects at their receivers and follow created inventory."""

import z3

from tools import (
    action_sites,
    finite_plan,
    location_ir,
    room_closure,
    story_deposit,
    story_effects,
    symbolic,
    victory_slice,
)


def pickups(compiler):
    """Index grammar pickup rules before filtering by initial location."""
    for row in compiler.rules:
        if not compiler.take.intersection(row.get("actions", ())):
            continue
        direct = location_ir.positive(finite_plan.Relation(row), "direct")
        if (
            len(direct) == 1
            and row["effects"].get(f"parent:{direct[0]}") == compiler.player
        ):
            yield direct[0], row


def instruments(compiler, portable, rows):
    """The fixed receiver of a binary action supplies its location."""
    for row in rows:
        if not row.get("params") or "exit" in row:
            continue
        rule = finite_plan.Relation(row)
        tools = location_ir.positive(rule, "indirect")
        if len(tools) != 1 or tools[0] not in portable:
            continue
        _, direct, _ = compiler.local(row, rule)
        if len(direct) != 1 or direct[0] in portable or direct[0] in compiler.rooms:
            continue
        if compiler.homes(direct[0]):
            yield row, direct[0], tools[0]


def fixtures(compiler, portable, arcs):
    """Rebind portable tools before compiling both immediate and timed effects."""
    rows = list(instruments(compiler, portable, compiler.rules))
    sites = {(row["routine"], row["pc"]) for row, _, _ in rows}
    arcs[:] = [
        a for a in arcs if (a.rule.get("routine"), a.rule.get("pc")) not in sites
    ]
    for row, receiver, tool in rows:
        compiler.instruments[receiver].add(tool)
        arcs.extend(compiler.scoped(row, finite_plan.Relation(row)))


def literals(compiler):
    """Bind nullary grammar handlers guarded by an explicit location."""
    for row in compiler.rules:
        if row.get("params") or not row.get("actions") or "exit" in row:
            continue
        rule = finite_plan.Relation(row)
        rooms = rule.guards.get(location_ir.HERE)
        if not rooms or not rooms[2]:
            continue
        for room in set(rooms[1]) & compiler.rooms:
            action = compiler.render(rule, room, [], [], row["routine"])
            if action and (arc := compiler.bind(row, room, action)):
                yield arc


def room_events(compiler, ir):
    """Bind actor containment at room-event sites callable from the prompt loop."""
    wait = story_effects.standby(ir["grammar"])
    if not wait:
        return
    for row in compiler.rules:
        if row.get("params") or row.get("actions") or not row.get("gaps"):
            continue
        owner = row["routine"]
        rooms = compiler.rooms.intersection(
            compiler.local(row, finite_plan.Relation(row))[1]
        )
        if not rooms:
            continue
        fn = compiler.index.functions[owner]
        guards = fn["guards"].get(str(row["pc"]), ())
        tests = [victory_slice.predicate(fn, *g) for g in guards]
        if not any(k == "input:0" and positive for k, _, positive in tests):
            continue
        held = list(actor_tests(compiler, fn, guards))
        if held and any(room_closure.location_calls(compiler.index, owner, tests)):
            for room in sorted(rooms):
                bound = dict(row, guards=[*row["guards"], *held])
                if arc := compiler.bind(bound, room, (wait,)):
                    yield arc


def actor_tests(compiler, fn, guards):
    """Resolve literal-object tests against the runtime actor global."""
    for pc, truth in guards:
        atom = fn["tests"][str(pc)]["value"]
        expr = fn["defs"].get(str(atom.get("ref")), {})
        if expr.get("op") == "inside":
            obj, dest = expr["args"]
            role = compiler.roles.get(f"global:{dest.get('global',{}).get('slot')}")
            if role == "actor" and "word" in obj:
                yield (f"parent:{obj['word']}", [compiler.player], truth)


def spawn_sites(compiler, ir, item):
    """Project computed destinations under room and parser constraints."""
    index = compiler.index
    field = f"parent:{item}"
    for site, value in index.writers[field]:
        if "ref" not in value:
            continue
        row, tests = spawn_rule(index, site)
        yield from bind_spawn(compiler, ir, field, row, tests)


def spawn_rule(index, site):
    """Separate action dispatch conditions from persistent state."""
    owner, effect, _ = index.sites[site]
    fn = index.functions[owner]
    tests = [
        victory_slice.predicate(fn, *g) for g in fn["guards"].get(str(effect["pc"]), ())
    ]
    params = [(index.roles[k], vs, p) for k, vs, p in tests if k in index.roles]
    state = [
        test for test in tests if test[0] in index.fields and test[0] not in index.roles
    ]
    row = {"routine": owner, "pc": effect["pc"], "params": params, "guards": state}
    return row, tests


def bind_spawn(compiler, ir, field, row, tests):
    """Instantiate the action only in rooms with a proved destination."""
    owner = row["routine"]
    rule = finite_plan.Relation(row)
    direct = location_ir.positive(rule, "direct")
    if len(direct) != 1 or not location_ir.positive(rule, "action"):
        return
    proof = symbolic.Compiler(
        {"fields": compiler.index.fields, "functions": ir["functions"]}
    )
    summary = proof.summary(owner, 1, row["pc"])
    if proof.unsupported:
        return
    for room, dest in destinations(compiler, proof, summary, field, tests):
        command = compiler.render(rule, room, direct, [], owner)
        if command:
            source = dict(
                row,
                effects={field: dest},
                guards=[
                    *row["guards"],
                    (f"parent:{direct[0]}", [compiler.player], True),
                ],
            )
            if arc := compiler.bind(source, room, command):
                yield arc


def destinations(compiler, proof, summary, field, tests):
    """Require the recovered conditions to imply one complete move at each site."""
    solver = z3.Solver()
    for key, values, positive in tests:
        if key in compiler.index.fields:
            ref = proof.memory.read(symbolic.ENTRY, key)
            solver.add(z3.Or(*(ref == n for n in values)) == positive)
    here = proof.memory.read(symbolic.ENTRY, location_ir.HERE)
    dest = proof.memory.read(summary.memory, field)
    for room in sorted(compiler.rooms):
        if solver.check(here == room, summary.live) != z3.sat:
            continue
        value = solver.model().eval(dest, model_completion=True).as_long()
        bad = z3.Or(summary.gap, z3.Not(summary.live), dest != value)
        if value in compiler.rooms and solver.check(here == room, bad) == z3.unsat:
            yield room, value


def created(compiler, ir, arcs, goal):
    """Compose missing GET sites with output writers and material transfers."""
    take = dict(pickups(compiler))
    fixtures(compiler, take, arcs)
    for arc in arcs:
        if arc.source == arc.target and any(
            arc.source in compiler.doors.get(int(k.split(":")[1]), ())
            for k in arc.rule.get("effects", {})
            if k.startswith("attribute:") and k.split(":")[1].isdigit()
        ):
            arc.rule.setdefault("guards", []).append(
                (compiler.actor, [arc.source], True)
            )
    arcs.extend(literals(compiler))
    arcs.extend(room_events(compiler, ir))
    requested = set(goal.get("budget", {}).get("items", ()))
    for gate in goal.get("gates", ()):
        requested.update(gate["equipment"])
    for item in sorted(requested & take.keys()):
        if not compiler.initial[f"parent:{item}"]:
            arcs.extend(spawn_sites(compiler, ir, item))
            arcs.extend(list(acquire(compiler, ir, arcs, item, take[item])))


def acquire(compiler, ir, arcs, item, pickup):
    """Derive fresh pickup sites and required placements from literal outputs."""
    field = f"parent:{item}"
    rule = finite_plan.Relation(pickup)
    for arc in arcs:
        dest = arc.rule.get("effects", {}).get(field)
        if (
            not dest
            or dest == compiler.player
            or dest in location_ir.positive(finite_plan.Relation(arc.rule), "indirect")
        ):
            continue
        rooms = {dest} if dest in compiler.rooms else compiler.homes(dest)
        for room in sorted(rooms):
            commands = compiler.render(rule, room, [item], [], pickup["routine"])
            if commands and (take := compiler.bind(pickup, room, commands)):
                take.rule["guards"].append([field, [dest], True])
                if dest != room:
                    yield from material(compiler, ir, arc, dest, take)
                yield take


def material(compiler, ir, arc, dest, take):
    """A conversion inside a closed container requires opening it for transfers."""
    opened = f"attribute:{dest}:{action_sites.open_bit(ir)}"
    inputs = [
        int(k.split(":")[1])
        for k, vs, p in arc.rule["guards"]
        if k.startswith("parent:") and p and vs == [dest]
    ]
    if inputs and any(
        k == opened and vs == [0] and p for k, vs, p in arc.rule["guards"]
    ):
        take.rule["guards"].append((opened, [1], True))
        for transfer in story_deposit.arcs(
            compiler, ir, {"items": inputs, "holder": dest}
        ):
            transfer.rule["guards"].append((opened, [1], True))
            yield transfer

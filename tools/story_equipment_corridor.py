"""Solve ordered dynamic corridors."""

from math import gcd
from struct import unpack_from
import networkx as nx
from tools import (
    finite_plan as fp,
    location_ir as li,
    story_motion,
    story_equipment_grid as grid,
    story_equipment_vehicle as sv,
)


def finish(args, table, goal, prefix):
    """Advance a successful equipment plan through guarded dynamic exits."""
    for gate in goal.get("gates", ()):
        try:
            session = sv.Session(args, table, prefix)
            with open(args.story, "rb") as story:
                cross(session, gate, story.read())
            if session.state[li.HERE] == gate["target"]:
                return final(session, goal)
        except (StopIteration, nx.NetworkXException):
            continue
    return None


def sequences(c, data, target):
    """Find a room array looked up by an exit routine."""
    for owner, fn in c.index.functions.items():
        if target not in sv.properties(c.index, owner):
            continue
        for e in fn["effects"]:
            if (
                e["op"] != "call"
                or len(e["args"]) != 3
                or sv.field(e["args"][1]) != li.HERE
            ):
                continue
            base = c.initial.get(sv.field(e["args"][2]), 0)
            if not base or base + 2 > len(data):
                continue
            count = unpack_from(">H", data, base)[0]
            if not 1 < count <= len(c.rooms) or base + 2 + 2 * count > len(data):
                continue
            rooms = unpack_from(f">{count}H", data, base + 2)
            if rooms[0] == target and set(rooms) <= set(c.rooms):
                yield owner, rooms[::-1]


def unary(c, codes, obj, color=False):
    """Bind an explicit noun and optionally its disambiguating adjective."""
    noun = c.lexicon[1][obj][0]
    if not color:
        noun = min(
            c.lexicon[1][obj],
            key=lambda word: sum(word in words for words in c.lexicon[1].values()),
        )
    if color and c.lexicon[2].get(obj):
        noun = c.lexicon[2][obj][0] + " " + noun
    for code in codes:
        templates = [
            r["template"]
            for r in c.templates.get(code, ())
            if r["template"]
            and "<direct>" in r["template"]
            and "<indirect>" not in r["template"]
        ]
        if templates:
            return min(templates, key=len).replace("<direct>", noun)
    raise StopIteration


def writers(c, key):
    """Enumerate object actions that can establish a field."""
    for site, val in c.index.writers.get(key, ()):
        owner, e, _ = c.index.sites[site]
        fn = c.index.functions[owner]
        for obj in sv.properties(c.index, owner):
            yield obj, val, fn, e["pc"]


def consumables(c, rooms):
    """Regress a room-entry hazard through a nested object's action."""
    for owner, fn in c.index.functions.items():
        if not set(rooms).intersection(sv.properties(c.index, owner)):
            continue
        for e in fn["effects"]:
            if e["op"] != "call":
                continue
            tests = sv.guards(fn, e["pc"])
            if not any(k == "input:0" and p for k, _, p in tests):
                continue
            for key, vals, pos in tests:
                if not pos or vals != [0]:
                    continue
                for obj, val, handler, pc in writers(c, key):
                    box = c.initial.get(f"parent:{obj}")
                    if (
                        val.get("word")
                        and box in c.boundaries
                        and not c.initial.get(f"parent:{box}")
                    ):
                        yield box, unary(c, sv.action(c, handler, pc), obj)


def travel(s, destination):
    """Follow a static path and validate its endpoint."""
    path = s.route(destination)
    s.issue(*(x["arc"].commands[0] for x in path))
    if s.state[li.HERE] != destination:
        raise StopIteration
    return path


def reserve(s, rooms):
    """Wait for the providing actor, then retain the single-use resource."""
    c = s.table.compiler
    box, use = next(consumables(c, rooms))
    obj, _, fn, pc = next(
        x for x in writers(c, f"parent:{box}") if sv.field(x[1]) == li.HERE
    )
    test = next(t for t in sv.guards(fn, pc) if (t[0] or "").startswith("attribute:"))
    travel(s, c.initial["parent:" + test[0].split(":")[1]])
    for _ in range(s.args.wait_limit):
        if fp.matches(s.state[test[0]], test):
            break
        s.issue("z")
    s.issue(unary(c, sv.action(c, fn, pc), obj), unary(c, c.take, box))
    if s.state[f"parent:{box}"] != c.player:
        raise StopIteration
    return box, ["open " + c.lexicon[1][box][0], use]


def trade(c, door):
    """Find a consumptive exchange revealing a door."""
    prefix = "attribute:" + door.split(":")[1] + ":"
    for row in c.rules:
        if not any(
            k.startswith(prefix) and v == 0 and c.initial.get(k)
            for k, v in row["effects"].items()
        ):
            continue
        rule = fp.Relation(row)
        for item in li.positive(rule, "direct"):
            if row["effects"].get(f"parent:{item}") == 0:
                for actor in li.positive(rule, "indirect"):
                    yield actor, item, row


def approach(s, room):
    """Prepare an encounter and re-enter until the receiver is present."""
    c = s.table.compiler
    edge = s.route(room)[-1]["arc"]
    door = next(t[0] for t in edge.rule["guards"] if t[0].startswith("attribute:"))
    actor, item, rule = next(trade(c, door))
    travel(s, c.initial[f"parent:{item}"])
    s.issue(unary(c, c.take, item))
    last = travel(s, edge.source)[-1]["arc"]
    for _ in range(s.args.wait_limit):
        if s.state[f"parent:{actor}"] == edge.source:
            break
        s.issue(*s.graph[last.target][last.source]["arc"].commands, *last.commands)
    for test in rule["guards"]:
        if fp.matches(s.state[test[0]], test):
            continue
        _, _, fn, pc = next(
            x
            for x in writers(c, test[0])
            if x[0] == actor and fp.matches(x[1].get("word"), test)
        )
        s.issue(unary(c, sv.action(c, fn, pc), actor))
    opening = next(
        x.commands
        for x in s.table.arcs
        if x.source == edge.source and x.rule.get("effects", {}).get(door) == 1
    )
    s.issue(
        *c.render(fp.Relation(rule), edge.source, [item], [actor]),
        *opening,
        *edge.commands,
    )


def access(table, owner, rooms):
    """Select a common direction and actuator for the occupied passage."""
    for arc in table.arcs:
        if arc.source != rooms[0] or arc.rule.get("routine") != owner:
            continue
        if not any(
            (x.source, x.target, x.commands) == (*rooms[-2:], arc.commands)
            for x in table.arcs
        ):
            continue
        for alt in table.arcs:
            if alt.target != arc.target or alt.source not in rooms:
                continue
            for k, vs, p in alt.rule.get("guards", ()):
                if not k.startswith("global:") or p or vs != [0]:
                    continue
                for trigger in table.arcs:
                    if trigger.rule.get("effects", {}).get(k) and trigger.commands:
                        yield arc, trigger


def sensor(c, trigger):
    """Identify the child scan that controls a room actuator."""
    fn = c.index.functions[trigger.rule["routine"]]
    for e in fn["effects"]:
        if e["op"] != "call":
            continue
        helper = c.index.functions.get(e["args"][0].get("word", 0) * 2, {})
        for d in helper.get("defs", {}).values():
            if d["op"] == "child" and d["args"][0].get("word") in c.rooms:
                yield d["args"][0]["word"]


def enter(s, trigger, arc, count, keep):
    """Supply an expendable occupant before opening the transport."""
    c = s.table.compiler
    approach(s, trigger.source)
    place = next(sensor(c, trigger))
    bits = list(story_motion.risk_bits(c))
    item = next(
        i
        for i in c.lexicon[1]
        if i not in keep
        and s.state.get(f"parent:{i}") == c.player
        and not any(s.state.get(f"attribute:{i}:{b}") for b in bits)
    )
    s.issue(
        *s.graph[trigger.source][place]["arc"].commands,
        "drop " + c.lexicon[1][item][0],
        *s.graph[place][trigger.source]["arc"].commands,
        *trigger.commands,
        *arc.commands * count,
    )
    if s.state[li.HERE] != arc.target:
        raise StopIteration


def rotations(c, key):
    """Bind alternate rotation increments from the direct-object test."""
    for obj, _, fn, pc in writers(c, key):
        steps = sorted(
            (d["pc"], d["args"][1].get("word"))
            for d in fn["defs"].values()
            if d["op"] == "add" and sv.field(d["args"][0]) == key
        )
        if len(steps) != 2:
            continue
        choices = next(
            (
                d
                for d in fn["defs"].values()
                if d["op"] == "eq_any"
                and c.roles.get(sv.field(d["args"][0])) == "direct"
            ),
            None,
        )
        action = next(sv.action(c, fn, pc), None)
        lock = next(
            (
                k
                for k, vs, p in sv.guards(fn, pc)
                if not p and vs == [0] and k in c.initial
            ),
            None,
        )
        if not choices or not action or not lock:
            continue
        step = steps[int(obj not in [x.get("word") for x in choices["args"][1:]])][1]
        yield step, unary(c, [action], obj, True), action, lock


def alignment(c, data, arc, key):
    """Infer the exit orientation from the direction table and modular offset."""
    for owner, fn in c.index.functions.items():
        if arc.target not in sv.properties(c.index, owner):
            continue
        for e in fn["effects"]:
            if e["op"] != "call" or len(e["args"]) != 3:
                continue
            slot = grid.slot(e["args"][2])
            if slot is None:
                continue
            for angle, direction in grid.offsets(data, c, slot).items():
                if str(direction) != arc.rule["exit"].split(":")[-1]:
                    continue
                for d in fn["defs"].values():
                    if d["op"] != "signed_mod" or "ref" not in d["args"][0]:
                        continue
                    add = fn["defs"][str(d["args"][0]["ref"])]
                    if add["op"] == "add" and sv.field(add["args"][0]) == key:
                        yield angle - add["args"][1]["word"], d["args"][1]["word"], fn


def turns(delta, distance, modulus):
    """Solve delta * n = distance modulo a cycle, returning the least n."""
    factor = gcd(delta, modulus)
    if distance % factor:
        return None
    cycle = modulus // factor
    return (distance // factor * pow(delta // factor, -1, cycle)) % cycle


def shortest(c, key, angle, mod):
    """Select an exact modular move with the smallest command count."""
    choices = []
    for delta, cmd, action, lock in rotations(c, key):
        count = turns(delta, angle, mod)
        if count is not None:
            choices.append((count, cmd, action, lock))
    if not choices:
        raise StopIteration
    return min(choices, key=lambda row: row[0])


def unlock(c, lock):
    """Release an interlock with a property action."""
    post, _, handler, pc = next(
        x
        for x in writers(c, lock)
        if x[1].get("word") and list(sv.action(c, x[2], x[3]))
    )
    return unary(c, sv.action(c, handler, pc), post)


def orient(s, data, arc, key):
    """Choose a shortest exact rotation and release its exit."""
    c = s.table.compiler
    angle, mod, fn = next(alignment(c, data, arc, key))
    count, cmd, action, lock = shortest(c, key, angle - s.state[key], mod)
    latch = next(
        k
        for e in fn["effects"]
        for k, vs, p in sv.guards(fn, e["pc"])
        if k in c.initial
        and vs == [0]
        and not p
        and e["op"] == {"store_global": int(k.split(":")[1])}
    )
    panel = next(
        obj
        for obj, v, h, p in writers(c, latch)
        if v.get("word")
        and all(
            fp.matches(obj, test)
            for test in sv.guards(h, p)
            if c.roles.get(test[0]) == "direct"
        )
    )
    s.issue(
        unlock(c, lock),
        *([cmd] * count),
        unary(c, [action], panel, True),
        *arc.commands,
    )


def cross(s, gate, data):
    """Compose a dynamic crossing, delaying consumables until the destination."""
    c = s.table.compiler
    owner, rooms = next(sequences(c, data, gate["source"]))
    defs = c.index.functions[owner]["defs"].values()
    pos = next(
        s.state.get(sv.field(d["args"][0]))
        for d in defs
        if d["op"] == "eq_any"
        and s.state.get(sv.field(d["args"][0])) in rooms
        and "ref" in d["args"][1]
    )
    key = next(sv.field(d["args"][0]) for d in defs if d["op"] == "signed_mod")
    arc, trigger = next(access(s.table, owner, rooms))
    box, use = reserve(s, rooms[rooms.index(pos) + 1 :])
    enter(s, trigger, arc, rooms.index(pos) + 1, [box, *gate["equipment"]])
    orient(s, data, arc, key)
    if s.state[li.HERE] not in rooms:
        raise StopIteration
    s.issue(
        *use,
        *arc.commands * (len(rooms) - 1 - rooms.index(s.state[li.HERE])),
        gate["command"],
    )


def relocations(c, destination):
    """Find a selector latched after a mode-dependent player relocation."""
    for owner, fn in c.index.functions.items():
        for e in fn["effects"]:
            if e["op"] != "call" or len(e["args"]) < 2:
                continue
            value = fn["defs"].get(str(e["args"][1].get("ref")), {})
            if (
                not isinstance(value.get("op"), dict)
                or "phi" not in value["op"]
                or value["args"][0].get("word") != destination
            ):
                continue
            for key, rooms, positive in sv.guards(fn, e["pc"]):
                if key == "parent:*" and positive:
                    for selector, value in latched(fn):
                        yield owner, rooms[0], selector, value


def latched(fn):
    """Identify a mode compared with a constant and overwritten by a selector."""
    for store in fn["effects"]:
        if not isinstance(store["op"], dict) or "store_global" not in store["op"]:
            continue
        mode = f"global:{store['op']['store_global']}"
        for d in fn["defs"].values():
            if (
                d["op"] == "eq_any"
                and sv.field(d["args"][0]) == mode
                and "word" in d["args"][1]
            ):
                yield sv.field(store["args"][0]), d["args"][1]["word"]


def controls(c, owner, selector):
    """Pair a numeric setting action with the actuator that uses it."""
    for obj, val, fn, pc in writers(c, selector):
        if "global" not in val:
            continue
        room = c.initial.get(f"parent:{obj}")
        if room not in c.rooms:
            continue
        for trigger in sv.triggers(c, room, owner):
            templates = sv.formats(c, sv.action(c, fn, pc), c.lexicon[1][obj][0])
            yield room, min(templates, key=len), trigger


def follower(s, destination):
    """Identify a present orderable actor with movement to the control room."""
    c = s.table.compiler
    for row in c.rules:
        for actor in li.positive(fp.Relation(row), "actor"):
            key = f"parent:{actor}"
            if (
                actor != c.player
                and s.state.get(key) == s.state[li.HERE]
                and row["effects"].get(key) == destination
            ):
                return c.lexicon[1][actor][0]
    raise StopIteration


def release(s, exit_arc):
    """Bind a room-specific lock action to its carried instrument."""
    c = s.table.compiler
    door = next(
        int(k.split(":")[1])
        for k, _, _ in exit_arc.rule["guards"]
        if k.startswith("attribute:")
    )
    name = " ".join((c.lexicon[2].get(door, ())[:1] + c.lexicon[1][door][:1]))
    for row in c.rules:
        if not any(
            k == li.HERE and v == [exit_arc.source] and p for k, v, p in row["guards"]
        ):
            continue
        rule = fp.Relation(row)
        if li.positive(rule, "direct") != [door]:
            continue
        for item in li.positive(rule, "indirect"):
            if s.state.get(f"parent:{item}") == c.player:
                cmd = next(sv.formats(c, li.positive(rule, "action"), name))
                return cmd.replace("<indirect>", c.lexicon[1][item][0]), "open " + name
    raise StopIteration


def final(s, goal):
    """Coordinate a remote mode change while occupying the movable room."""
    c = s.table.compiler
    edge = next(
        x for x in s.table.arcs if x.target == goal["room"] and x.rule.get("exit")
    )
    owner, car, selector, mode = next(relocations(c, edge.source))
    station, template, trigger = next(controls(c, owner, selector))
    actor = follower(s, station)
    s.graph.remove_edges_from(list(s.graph.in_edges(car)))
    travel(s, station)
    s.graph = sv.network(s.table)
    reset = template.replace("<indirect>", str(s.state[selector]))
    s.issue(template.replace("<indirect>", str(mode)), trigger, f"{actor}, wait")
    s.travel(car)
    s.issue(f"{actor}, {reset} and {trigger}")
    if s.state[li.HERE] != edge.source:
        return None
    return [*s.commands, *release(s, edge), *edge.commands]

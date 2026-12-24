"""Infer portable vehicles and intercept cargo along a drifting room sequence."""

import networkx as nx
from tools import story_barriers, story_freight as cargo, story_ops, location_ir


def departure(c, root, room):
    """Recover the movement verb from its exclusion of rooms already in transit."""
    fn = c.index.functions[root]
    for e in fn["effects"]:
        tests = story_barriers.conditions(fn, e["pc"])
        if any(k == location_ir.HERE and room in vs and not p for k, vs, p in tests):
            roles = story_ops.bindings(tests, c.roles)
            if roles.get("action"):
                return roles
    return None


def disembark(c, forms):
    """Bind a unary handler that moves the active actor back to HERE."""
    for form in forms:
        if form["arity"] != 1:
            continue
        for e in c.index.functions.get(form["routine"], {}).get("effects", ()):
            if e["op"] == "move":
                keys = [
                    f"global:{arg.get('global',{}).get('slot')}" for arg in e["args"]
                ]
                if c.roles.get(keys[0]) == "actor" and keys[1] == location_ir.HERE:
                    yield {"action": [form["action"]]}


def vehicles(c, room):
    """Match a location-relative replacement to a receiver with transit guards."""
    receivers = {root: obj for obj, _, root in story_barriers.roots(c)}
    for vessel, _, owner in story_barriers.roots(c):
        launch = departure(c, owner, room)
        if not launch:
            continue
        for root, value, roles in cargo.writers(c, vessel):
            obj = receivers.get(root)
            if obj and "global" in value and roles.get("indirect") and c.homes(obj):
                yield obj, roles, launch


def prepare(trip, obj, roles, launch):
    """Activate the receiver with its instrument, board, and begin transit."""
    c = trip.c
    tool = roles["indirect"][0]
    trip.fetch(tool)
    trip.walk(min(c.homes(obj)))
    template = next(
        t["template"]
        for action in roles["action"]
        for t in c.templates[action]
        if t["template"] and "<indirect>" in t["template"]
    )
    trip.issue(
        template.replace("<direct>", c.lexicon[1][obj][0]).replace(
            "<indirect>", c.lexicon[1][tool][0]
        )
    )
    board = next(
        a
        for a in trip.arcs
        if a.commands
        and a.source == trip.room
        and a.rule.get("effects", {}).get(c.actor) == obj
    )
    trip.issue(*board.commands, *cargo.commands(c, trip.room, launch, obj))


def intercept(trip, room):
    """Advance only up to the first native prompt at the cargo's location."""
    trip.see()
    for _ in range(trip.args.wait_limit):
        if trip.room == room:
            return
        trip.issue(trip.c.standby)
        trip.see()
    if trip.room != room:
        raise ValueError("transit missed cargo")


def retrieve(trip, item, holder, vehicle, loan):
    """Take a floating container and land at a reachable shore before opening it."""
    c = trip.c
    start = trip.room
    box = c.initial[cargo.parent(item)]
    room = min(c.homes(box))
    prepare(trip, *vehicle)
    intercept(trip, room)
    trip.take(box)
    if trip.see()[cargo.parent(box)] != c.player:
        raise ValueError("cargo unavailable")
    shore = next(
        r
        for r in trip.net[trip.room]
        if nx.has_path(trip.net, r, start) and r != trip.room
    )
    trip.walk(shore)
    trip.issue(*cargo.commands(c, shore, next(disembark(c, c.forms)), vehicle[0]))
    trip.change(c.boundaries[box][0][0], 1, room)
    trip.take(item)
    trip.walk(start)
    trip.deposit(holder, item)
    if loan:
        trip.issue("drop all")
        trip.take(loan)
    if trip.see()[cargo.parent(item)] != holder:
        raise ValueError("cargo missing from deposit")
    return trip.point


def deliver(trip, budget, missing, loan):
    """Connect inaccessible cargo to trajectories recognized by vehicle code."""
    c = trip.c
    for item in missing:
        box = c.initial[cargo.parent(item)]
        if not box or not c.boundaries.get(box):
            continue
        for room in c.homes(box):
            for vehicle in vehicles(c, room):
                if loan:
                    trip.issue("drop all")
                    trip.take(loan)
                return retrieve(trip, item, budget["holder"], vehicle, loan)
    return trip.point

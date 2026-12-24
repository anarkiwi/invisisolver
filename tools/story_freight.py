"""Discover cargo routes across inventory barriers and vehicle-only regions."""

from dataclasses import dataclass
import networkx as nx

from tools import (
    finite_plan,
    panel,
    story_barriers,
    story_interrupts,
    story_motion,
    story_ops,
    story_effects,
    producers,
    story_deposit,
)


def parent(obj):
    """Address the containment link."""
    return f"parent:{obj}"


def writers(c, item):
    """Bind constant object moves to their receiving grammar handlers."""
    for site, value in c.index.writers[parent(item)]:
        root, effect, _ = c.index.sites[site]
        tests = story_barriers.conditions(c.index.functions[root], effect["pc"])
        roles = story_ops.bindings(tests, c.roles)
        if roles.get("action"):
            yield root, value, roles


def commands(c, room, roles, obj):
    """Recover argument order from the command grammar."""
    rule = finite_plan.Relation({"actions": roles["action"]})
    return c.render(rule, room, [obj], roles.get("indirect", []))


@dataclass
class Shuttle:
    """A movable container with distinct dispatch verbs at either end."""

    carrier: int
    stops: dict


def shuttles(c):
    """Pair complementary fixed destinations of a portable receiver."""
    for obj, _, owner in story_barriers.roots(c):
        home = c.initial.get(parent(obj))
        if home not in c.rooms:
            continue
        stops = {
            v["word"]: commands(c, home, roles, obj)
            for r, v, roles in writers(c, obj)
            if r == owner and v.get("word") in c.rooms
        }
        if home in stops and len(stops) == 2 and all(stops.values()):
            yield Shuttle(obj, stops)


def conversions(c, item):
    """Recover a closed-container input and an indirect tool from a product writer."""
    for root, value, roles in writers(c, item):
        box = value.get("word")
        if not box or not roles.get("indirect") or not c.homes(box):
            continue
        for key, vs in roles.items():
            if vs != [box] or not key.startswith("parent:"):
                continue
            for obj, _, owner in story_barriers.roots(c):
                if root == owner:
                    yield box, int(key.split(":")[1]), roles["indirect"][0], commands(
                        c, min(c.homes(box)), roles, obj
                    )


def sources(c, point, holder):
    """Find an active carried source and an active deposit available for loan."""
    for bit in story_motion.risk_bits(c):
        lit = [i for i in c.lexicon[1] if point.state.get(f"attribute:{i}:{bit}")]
        for loan in lit:
            if point.state[parent(loan)] == holder:
                for lamp in lit:
                    if point.state[parent(lamp)] == c.player:
                        yield bit, loan, lamp


def graph(arcs):
    """Use commanded room transitions, including temporarily unsupported exits."""
    net = nx.DiGraph()
    for arc in arcs:
        if arc.commands and arc.source and arc.source != arc.target:
            net.add_edge(arc.source, arc.target, commands=arc.commands)
    return net


class Trip:
    """Compose an excursion, committing its changes only at verified prompts."""

    def __init__(self, args, table, point):
        self.args = args
        self.c = table.compiler
        self.arcs = table.arcs
        self.net = graph(self.arcs)
        self.point = type(point)(point.commands, point.state.copy(), point.room)
        self.room = point.room
        self.pending = []

    def issue(self, *commands_):
        """Accumulate commands through the next observation."""
        self.pending.extend(commands_)

    def walk(self, dest):
        """Compose a room path in command order."""
        path = nx.shortest_path(self.net, self.room, dest)
        for src, target in nx.utils.pairwise(path):
            self.issue(*self.net[src][target]["commands"])
        self.room = dest

    def see(self):
        """Check planned and observed movements before consuming the cargo."""
        position = self.point
        commands_ = position.commands + self.pending
        turns = panel.replay_trace(
            self.args.solver, self.args.story, self.args.seed, commands_
        )
        if len(turns) != len(commands_) + 1:
            raise ValueError("incomplete trip replay")
        for i in range(len(position.commands) + 1, len(commands_) + 1):
            position.advance(turns[i], i, commands_)
        self.pending = []
        self.room = position.room
        return position.state

    def take(self, *items):
        """Select a grammar pickup by its parent assignment."""
        for item in items:
            arc = next(
                a
                for a in self.arcs
                if a.commands
                and self.c.take.intersection(a.rule.get("actions", ()))
                and a.rule["effects"].get(parent(item)) == self.c.player
            )
            self.issue(*arc.commands)

    def deposit(self, box, *items):
        """Render the previously bound general containment operation."""
        for item in items:
            command = self.c.deposit_template
            for role, obj in (("<direct>", item), ("<indirect>", box)):
                name = producers.object_phrase(
                    self.c.lexicon, obj, self.c.player, self.room
                )
                if not name:
                    name = self.c.lexicon[1][obj][0]
                command = command.replace(role, name)
            self.issue(command)

    def change(self, key, value, room=None):
        """Select a local action by its projected effect."""
        arc = next(
            a
            for a in self.arcs
            if a.commands
            and a.source == (room or self.room)
            and a.rule.get("effects", {}).get(key) == value
        )
        self.issue(*arc.commands)

    def fetch(self, item):
        """Travel to an initial pickup and take it."""
        current = self.point.state[parent(item)]
        self.walk(current if current in self.c.rooms else min(self.c.homes(item)))
        self.take(item)


def protect(trip):
    """Preserve inventory guards of arrival callbacks."""
    c = trip.c
    for room, _, root in story_barriers.roots(c):
        if room in c.rooms:
            for key, _, _ in story_interrupts.protection(
                c, c.index.functions[root], room
            ):
                yield int(key.split(":")[1])


def transfer(trip, shuttle, product, recipe, lights):
    """Send cargo independently when a narrow crossing excludes inventory."""
    _, material, tool, _ = recipe
    c = trip.c
    carrier = shuttle.carrier
    top = c.initial[parent(carrier)]
    bottom = next(r for r in shuttle.stops if r != top)
    approach = nx.shortest_path(trip.net, top, bottom)[-2]
    _, loan, lamp = lights
    escort = list(protect(trip))
    trip.issue("drop all")
    trip.take(lamp, loan, *escort)
    trip.fetch(tool)
    trip.walk(top)
    trip.deposit(carrier, loan, tool)
    trip.issue(*c.light_on)
    trip.fetch(material)
    trip.walk(top)
    trip.deposit(carrier, material)
    trip.issue(*shuttle.stops[bottom])
    trip.walk(approach)
    trip.issue("drop all")
    trip.walk(bottom)
    trip.take(loan, material, tool)
    operate(trip, recipe, product)
    trip.walk(bottom)
    trip.deposit(carrier, product, loan)
    trip.issue("drop all")
    trip.walk(approach)
    trip.take(lamp, *escort)
    trip.walk(top)
    trip.issue(*shuttle.stops[top])
    trip.take(loan, product)
    if trip.see()[parent(product)] != c.player:
        raise ValueError("unconfirmed conversion")


def configure(c, ir):
    """Retain only grammar forms declaring a direct-to-indirect transfer."""
    c.deposit_template = next(
        row["template"]
        for form, _ in story_deposit.transfers(c.index, ir["grammar"])
        for row in form["templates"]
        if row["template"]
        and "<indirect>" in row["template"]
        and "<direct>" in row["template"]
    )
    c.standby = story_effects.standby(ir["grammar"])


def conserve(args, table, point, holder):
    """Switch to a deposited light before consuming the independent return light."""
    trip = Trip(args, table, point)
    bit, loan, lamp = next(sources(trip.c, point, holder))
    key = f"attribute:{lamp}:{bit}"
    trip.c.light_on = next(
        a.commands
        for a in trip.arcs
        if a.source == point.room
        and a.commands
        and a.rule.get("effects", {}).get(key) == 1
    )
    trip.change(key, 0)
    trip.issue("drop all")
    trip.take(loan)
    if trip.see()[parent(loan)] != trip.c.player:
        raise ValueError("missing loan")
    return trip.point, (bit, loan, lamp)


def convert(args, table, point, budget, missing):
    """Select an inter-room carrier bridging the product's local region."""
    c = table.compiler
    for item in missing:
        for recipe in conversions(c, item):
            start, lights = conserve(args, table, point, budget["holder"])
            trip = Trip(args, table, start)
            station = min(c.homes(recipe[0]))
            candidates = [
                s
                for s in shuttles(c)
                if any(r in trip.net[station] for r in s.stops)
                and c.initial[parent(s.carrier)] not in trip.net[station]
            ]
            if not candidates:
                continue
            transfer(trip, candidates[0], item, recipe, lights)
            trip.walk(point.room)
            trip.deposit(budget["holder"], item)
            trip.issue("drop all")
            trip.take(lights[1])
            if trip.see()[parent(item)] == budget["holder"]:
                return trip.point, lights
    return point, None


def operate(trip, recipe, product):
    """Close the input chamber before operating its instrument."""
    box, material, _, operation = recipe
    station = min(trip.c.homes(box))
    trip.walk(station)
    key = next(
        k
        for a in trip.arcs
        if a.source == station
        for k, v in a.rule.get("effects", {}).items()
        if k.startswith(f"attribute:{box}:") and v == 0
    )
    trip.change(key, 1)
    trip.deposit(box, material)
    trip.change(key, 0)
    trip.issue(*operation)
    trip.change(key, 1)
    trip.take(product)

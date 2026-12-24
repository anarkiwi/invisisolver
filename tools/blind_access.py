"""Regress blocked passages through instrument, containment and load constraints."""

from collections import defaultdict
from functools import partial

from tools import (
    finite_plan,
    joint_inventory,
    joint_plan,
    joint_replay,
    location_load,
    producers,
    room_history,
)


def carried(guards, player):
    """Find required custody, including an object that can be put down locally."""
    for key, values, positive in guards:
        if positive and player in values and key.startswith(("parent:", "access:")):
            yield int(key.split(":")[1])


def collect(compiler, site, stow, args, prefix):
    """Use a fitted carrier for access goals and direct inventory for tool goals."""
    if not stow:
        site = {k: v for k, v in site.items() if k != "item"}
    return joint_replay.solve(compiler, site, [], args, prefix)


def phrase(compiler, item, room):
    """Render a qualified noun when another object shares the same head."""
    return producers.object_phrase(compiler.lexicon, item, compiler.player, room)


def portable(compiler, rows, tests, room):
    """Follow local guards to objects whose initial locations lie elsewhere."""
    needs = set()
    for row in joint_plan.relevance(rows, tests):
        for obj in carried(row["guards"], compiler.player):
            if (
                obj != compiler.player
                and room not in compiler.homes(obj)
                and compiler.tree.parent.get(obj)
            ):
                needs.add(obj)
    return needs


class Access:
    """Decompose fetching a remote operand into guarded passages and local plans."""

    def __init__(self, compiler, graph, arcs):
        self.compiler = compiler
        self.graph = graph
        self.local = defaultdict(list)
        self.exits = {}
        self.done = set()
        self.inventory = set()
        self.steps = []
        for arc in arcs:
            if arc.source != arc.target:
                self.exits.setdefault(
                    (arc.source, arc.target), arc.rule.get("guards", [])
                )
            elif arc.commands:
                self.local[arc.source].append(dict(arc.rule, commands=arc.commands))

    @property
    def room(self):
        """Return the last requested site."""
        return self.steps[-1][0]

    def add(self, room, *operations):
        """Delegate routing to the VM-checked movement planner."""
        self.steps.extend((room, op, None) for op in operations)

    def achieve(self, room, tests):
        """Require a conjunction in one live prompt."""
        site = {"room": room, "rows": self.local[room], "tests": tests}
        self.add(room, partial(joint_replay.solve, self.compiler, site, []))

    def barriers(self, dest):
        """Recursively acquire external inputs of initially blocked passages."""
        start = self.room
        for _, end in room_history.itinerary(self.graph, start, dest, set()):
            guards = self.exits.get((start, end), [])
            tests = [t for t in guards if t[0] != self.compiler.actor]
            if (
                tests
                and (start, end) not in self.done
                and not finite_plan.satisfies(
                    finite_plan.normalize(tests), self.compiler.initial
                )
            ):
                self.done.add((start, end))
                self.done.add((end, start))
                for obj in sorted(
                    portable(self.compiler, self.local[start], tests, start)
                ):
                    self.fetch(obj)
                self.achieve(start, guards)
            start = end

    def fetch(self, item, stow=False):
        """Resolve the containing room and recurse before moving the item."""
        if item in self.inventory:
            return
        self.inventory.add(item)
        c = self.compiler
        (room,) = c.homes(item)
        self.barriers(room)
        tests = [[f"parent:{item}", [c.player], True]]
        for obj in sorted(portable(c, self.local[room], tests, room)):
            self.fetch(obj)
        site = {"room": room, "item": item, "test": tests[0], "rows": self.local[room]}
        self.add(room, partial(collect, c, site, stow))


def landing(table, report):
    """Select a boot event restoring access to a required consumable container."""
    carriers = {f"parent:{pool['parent']}" for pool in report["pools"]}
    return min(
        (
            x
            for x in table.arcs
            if not x.source
            and any(x.rule.get("effects", {}).get(k) == x.target for k in carriers)
        ),
        key=lambda x: x.cost,
    )


def credentials(access, edge):
    """Find all carried inputs of a passage, including rewards without a home."""
    room, _ = edge
    tests = [g for g in access.exits[edge] if g[0] != access.compiler.actor]
    return {
        item
        for row in joint_plan.relevance(access.local[room], tests)
        for item in carried(row["guards"], access.compiler.player)
    }


def switches(access, report):
    """Identify the outbound control and authorization for each gated region."""
    for cut in report["cuts"]:
        source, room = cut["source"], cut["target"]
        for switch in report["switches"]:
            dest = switch["destination"]
            if switch["room"] == room and dest != source:
                for item in credentials(access, (room, dest)):
                    yield room, {
                        "origin": source,
                        "room": room,
                        "destination": dest,
                        "key": item,
                        "goals": cut["required_for"],
                    }


def freight(compiler, steps, store):
    """Locate a pickup whose load precludes carrying the survival container."""
    (load,) = compiler.loads
    state = compiler.initial
    _, _, weight = location_load.forest(state, load)
    for i, (_, cmd, _) in enumerate(steps):
        if getattr(cmd, "func", None) is collect:
            item = cmd.args[1]["item"]
            if weight(item) + weight(store) > state[f"global:{load['limit']}"]:
                return i
    raise ValueError("no conflicting load")


def cache(access, store, return_to, keys):
    """Deposit at a shared waypoint and recover once the heavy transfer ends."""
    c = access.compiler
    steps = access.steps
    heavy = freight(c, steps, store)
    path = {
        room
        for _, room in room_history.itinerary(
            access.graph, access.room, return_to, set()
        )
    }
    last = max(i for i, (room, _, _) in enumerate(steps[:heavy]) if room in path)
    room = steps[last][0]
    spare = {
        obj
        for key in keys
        if (choice := joint_inventory.carrier(c, c.initial, key))
        for obj in c.tree.contents[choice[0]]
        if obj not in keys
    }
    unload = [
        (room, "drop " + phrase(c, obj, room), None) for obj in sorted(spare | {store})
    ]
    steps.insert(heavy, (steps[heavy][0], "drop all", None))
    steps[last + 1 : last + 1] = unload
    access.add(room, "get " + phrase(c, store, room), "open " + phrase(c, store, room))


def provision(access, boot, store, items, return_to):
    """Resolve initial containment, gated pickups and reusable carrying space."""
    c = access.compiler
    room = boot.target
    access.add(room, None)
    access.achieve(room, [[c.actor, [room], True]])
    access.add(room, "drop all", "get " + phrase(c, store, room))
    remaining = set(items)
    while remaining:

        def distance(item):
            (home,) = c.homes(item)
            return (
                len(room_history.itinerary(access.graph, access.room, home, set())),
                item,
            )

        obj = min(remaining, key=distance)
        remaining.remove(obj)
        access.fetch(obj, True)
    cache(access, store, return_to, items)

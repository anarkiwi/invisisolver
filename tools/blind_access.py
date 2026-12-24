"""Regress blocked passages through instrument, containment and load constraints."""

from collections import defaultdict
from functools import partial

import networkx as nx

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
    """Find each pickup incompatible even with an otherwise empty inventory."""
    state = compiler.initial
    conflicts = set()
    for load in compiler.loads:
        if load["actor"] != compiler.player:
            continue
        _, counted, weight = location_load.forest(state, load)
        base = weight(compiler.player) - sum(map(weight, counted))
        limit = state[f"global:{load['limit']}"]
        for i, (_, cmd, _) in enumerate(steps):
            if getattr(cmd, "func", None) is collect:
                item = cmd.args[1]["item"]
                if item != store and base + weight(item) + weight(store) > limit:
                    conflicts.add(i)
    return sorted(conflicts)


def staging(graph, steps, first, return_to):
    """Choose the latest candidate minimizing directed travel after the pickups."""
    net = nx.DiGraph(
        (edge["object"], edge["to"]) for edge in graph["edges"] if "directions" in edge
    )
    end = steps[-1][0]
    net.add_nodes_from([end, return_to])
    outward = nx.single_source_shortest_path_length(net, end)
    onward = nx.single_source_shortest_path_length(net.reverse(copy=False), return_to)
    choices = [
        (outward[room] + onward[room], -min(i + 1, first), room)
        for i, (room, _, _) in enumerate(steps[: first + 1])
        if room in outward and room in onward
    ]
    if not choices:
        raise ValueError("no reachable deposit before conflicting pickup")
    _, offset, room = min(choices)
    return -offset, room


def demands(compiler, steps, keys):
    """Propagate future tool and credential requirements backwards."""
    needed = set(keys)
    for i in reversed(range(len(steps))):
        cmd = steps[i][1]
        if getattr(cmd, "func", None) in (collect, joint_replay.solve):
            site = cmd.args[1]
            tests = site.get("tests") or [site["test"]]
            needed.update(carried(tests, compiler.player))
            for row in joint_plan.relevance(site["rows"], tests):
                needed.update(carried(row["guards"], compiler.player))
        yield i, needed.copy()


def release(compiler, room, required, args, prefix):
    """Retire counted inventory while keeping every required containment path."""
    state = joint_replay.prompt(args, compiler, prefix)
    drops = set()
    for load in compiler.loads:
        if load["actor"] == compiler.player:
            tree, counted, _ = location_load.forest(state, load)
            drops.update(counted)
            for item in required:
                drops.difference_update(tree.path(item))
    nouns = [phrase(compiler, obj, room) for obj in sorted(drops)]
    return ["drop " + " and ".join(nouns)] if nouns else []


def assignments(compiler, keys, load):
    """Group credential pickups by their inferred storage limits."""
    state = compiler.initial
    groups = defaultdict(set)
    for key in keys:
        if choice := joint_inventory.carrier(compiler, state, key):
            box, form = choice
            prop = joint_inventory.capacity(
                compiler.index.functions[form["routine"]],
                compiler.roles,
                load["property"],
            )
            groups[box, state[f"property:{box}:{prop}"]].add(key)
    return groups


def make_space(compiler, keys, needed):
    """Evict only enough expendable contents to fit the requested credentials."""
    if len(compiler.loads) != 1 or not keys:
        return
    load = compiler.loads[0]
    state = compiler.initial
    tree, _, weight = location_load.forest(state, load)
    protected = {node for item in needed for node in tree.path(item)}
    for (box, capacity), items in assignments(compiler, keys, load).items():
        contents = tree.contents[box]
        excess = sum(map(weight, contents | items)) - capacity
        for obj in sorted(contents - protected, key=lambda o: (-weight(o), o)):
            if excess <= 0:
                break
            yield obj
            excess -= weight(obj)


def cache(access, store, return_to, keys):
    """Share a deposit across incompatible transfers until their last use."""
    c = access.compiler
    steps = access.steps
    conflicts = freight(c, steps, store)
    needs = dict(demands(c, steps, keys))
    offset, room = (
        staging(access.graph, steps, conflicts[0], return_to)
        if conflicts
        else (0, steps[0][0])
    )
    spare = set(make_space(c, keys, needs[offset]))
    if conflicts:
        spare.add(store)
        for i in reversed(conflicts):
            dest = steps[i][0]
            steps.insert(i, (dest, partial(release, c, dest, needs[i]), None))
    steps[offset:offset] = [
        (room, "drop " + phrase(c, obj, room), None) for obj in sorted(spare)
    ]
    if conflicts:
        access.add(
            room, partial(release, c, room, set(keys)), "get " + phrase(c, store, room)
        )
    room = access.room
    access.add(room, "open " + phrase(c, store, room))
    return needs[0] if conflicts else None


def provision(access, boot, store, items, return_to):
    """Resolve initial containment, gated pickups and reusable carrying space."""
    c = access.compiler
    room = boot.target
    access.add(room, None)
    access.achieve(room, [[c.actor, [room], True]])
    start = len(access.steps)
    access.add(room, "get " + phrase(c, store, room))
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
    needed = cache(access, store, return_to, items)
    if needed is not None:
        access.steps.insert(
            start, (room, partial(release, c, room, needed | {store}), None)
        )

"""Concrete V3 containment and symbolic lowering to direct parent tests."""

from collections import defaultdict
from itertools import product

import networkx as nx


def parents(fields):
    """Read parent fields from a state, assignment or domain map."""
    return {int(k[7:]): v for k, v in fields.items() if k.startswith("parent:")}


class Forest:
    """Rooms terminate spatial paths. Zero denotes an offstage root."""

    def __init__(self, state, rooms=()):
        self.parent = parents(state)
        self.rooms = set(rooms)
        self.contents = defaultdict(set)
        for obj, dest in self.parent.items():
            if dest:
                self.contents[dest].add(obj)

    def path(self, obj):
        """Yield the object through its spatial root, inclusive."""
        seen = set()
        while obj:
            if obj in seen:
                raise ValueError("containment cycle")
            seen.add(obj)
            yield obj
            if obj in self.rooms:
                break
            obj = self.parent.get(obj, 0)

    def location(self, obj):
        """Resolve the room through carriers and vehicles."""
        return next((n for n in self.path(obj) if n in self.rooms), 0)

    def possesses(self, actor, item):
        """Include items inside carried containers."""
        return actor != item and actor in self.path(item)

    def accessible(self, actor, item, closed):
        """Require a shared ancestor with no intervening closed boundary."""

        def reachable(obj):
            for node in self.path(obj):
                yield node
                if node != obj and node in closed:
                    break

        return not set(reachable(actor)).isdisjoint(reachable(item))

    def move(self, obj, dest):
        """Reparent an entire subtree without changing descendant links."""
        if not obj or obj in self.rooms or obj in self.path(dest):
            raise ValueError("invalid containment move")
        self.contents[self.parent.get(obj, 0)].discard(obj)
        self.parent[obj] = dest
        if dest:
            self.contents[dest].add(obj)


class Projection:
    """Compile relational guards over the finite set of possible parents."""

    def __init__(self, domains, rooms=(), boundaries=None):
        self.options = parents(domains)
        self.rooms = set(rooms)
        self.boundaries = boundaries or {}
        self.children = defaultdict(list)
        for obj, options in self.options.items():
            for dest in options:
                if dest:
                    self.children[dest].append(obj)

        graph = nx.DiGraph()
        graph.add_edges_from(
            (obj, dest)
            for dest, items in self.children.items()
            for obj in items
            if obj not in self.rooms
        )
        self.components = {
            obj: group
            for group in nx.strongly_connected_components(graph)
            for obj in group
            if len(group) > 1
        }

    def safe(self, obj, moves, group, seen):
        """Trace only possibly cyclic post-move parent chains."""
        if obj in seen:
            return
        if obj not in group:
            yield []
        elif obj in moves:
            yield from self.safe(moves[obj], moves, group, seen | {obj})
        else:
            options = self.options[obj]
            if options - group:
                yield [(f"parent:{obj}", sorted(options - group), True)]
            for dest in sorted(options & group):
                for path in self.safe(dest, moves, group, seen | {obj}):
                    yield [(f"parent:{obj}", [dest], True), *path]

    def paths(self, obj, targets, access, seen=frozenset()):
        """Each simple ancestry path is an alternative conjunctive witness."""
        if obj in self.rooms or obj in seen:
            return
        field = f"parent:{obj}"
        for dest in sorted(self.options.get(obj, ())):
            edge = (field, [dest], True)
            if dest in seen or dest == obj:
                continue
            if dest in targets:
                yield [edge]
            elif dest:
                for suffix in self.paths(dest, targets, access, seen | {obj}):
                    guards = self.boundaries.get(dest, ()) if access else ()
                    yield [edge, *guards, *suffix]

    def alternatives(self, test):
        """Lower empty/nonempty and transitive scope to parent memberships."""
        field, values, positive = test
        if field.startswith(("within:", "access:")):
            if not positive:
                raise ValueError("within requires positive targets")
            yield from self.paths(int(field[7:]), values, field.startswith("access:"))
        elif field.startswith("child:") and set(values) == {0}:
            dest = int(field[6:])
            links = [
                (f"parent:{obj}", [dest], not positive) for obj in self.children[dest]
            ]
            if positive:
                yield links
            else:
                for link in links:
                    yield [link]
        else:
            yield [test]

    def lower(self, tests, effects=None):
        """Distribute independent structural guards over their alternatives."""
        moves = parents(effects or {})
        checks = [self.alternatives(t) for t in tests]
        for obj, dest in moves.items():
            if obj == dest:
                return
            group = self.components.get(obj, ())
            if dest in group:
                checks.append(self.safe(dest, moves, group, {obj}))
        for parts in product(*checks):
            yield [guard for part in parts for guard in part]

"""Contract pure navigation into shortest paths with nondominated guard sets."""

from collections import defaultdict, deque
from dataclasses import dataclass

from .effects import ROOM


def _paths(edges, start):
    known = defaultdict(list)
    pending = deque([(start, frozenset(), ())])
    while pending:
        at, when, path = pending.popleft()
        if any(prev <= when for prev in known[at]):
            continue
        known[at].append(when)
        yield at, when, path
        for move in edges[at]:
            more = when.union(g for g in move.requires if g.key != ROOM)
            if not any(g._replace(positive=not g.positive) in more for g in more):
                pending.append((move.effect[1], more, (*path, move)))


@dataclass(init=False)
class Network:
    """All routes sharing a set of guards can use one predecessor-room test."""

    events: list
    paths: dict

    def __init__(self, initial, actions):
        edges = defaultdict(list)
        self.events = []
        starts = {initial[ROOM]}
        for a in actions:
            if a.effect[0] == ROOM and not a.extra:
                edges[a.source].append(a)
            else:
                self.events.append(a)
                starts.add(a.effect[1] if a.effect[0] == ROOM else a.source)
        self.paths = defaultdict(dict)
        stops = {a.source for a in self.events}
        for start in sorted(starts):
            for end, guards, path in _paths(edges, start):
                if end in stops:
                    self.paths[end].setdefault(tuple(sorted(guards)), {})[start] = path

"""Order unordered guarded transitions by last-writer support and interference."""

from collections import defaultdict
from itertools import combinations

import networkx as nx
import z3


class Scheduler:
    """Each transition fires once. All guards see the latest preceding effects."""

    def __init__(self, initial, actions):
        self.solver = z3.Solver()
        self.rank = {
            name: z3.Int(f"step_{i}") for i, name in enumerate(sorted(actions))
        }
        self.solver.add(z3.Distinct(*self.rank.values()))
        writers = defaultdict(dict)
        self.links = []
        for name in sorted(actions):
            for key, value in actions[name]["effects"].items():
                writers[key][name] = value
        for name in sorted(actions):
            action = actions[name]
            if action["terminal"]:
                self.solver.add(
                    *(self.rank[a] < self.rank[name] for a in self.rank if a != name)
                )
            for key, value in sorted(action["needs"].items()):
                if writers[key] or initial[key] != value:
                    self.support(name, key, value, writers[key], initial[key])

    def support(self, name, key, value, writers, initial):
        """Disable each conflicting writer unless superseded or postponed."""
        good = [w for w, v in writers.items() if w != name and v == value]
        bad = [w for w, v in writers.items() if w != name and v != value]
        rank = self.rank
        candidates = []
        if initial == value:
            candidates.append(z3.And([rank[name] < rank[w] for w in bad]))
        for src in good:
            safe = [z3.Or(rank[w] < rank[src], rank[name] < rank[w]) for w in bad]
            candidates.append(z3.And(rank[src] < rank[name], *safe))
        self.solver.add(z3.Or(candidates))
        self.links.append(
            {
                "consumer": name,
                "field": key,
                "value": value,
                "initial": initial == value,
                "producers": good,
                "threats": bad,
            }
        )

    def solve(self, *conditions):
        """Return a total extension, distinguishing exhaustion from unknown."""
        status = self.solver.check(*conditions)
        if status == z3.unknown:
            raise ValueError(self.solver.reason_unknown())
        if status == z3.unsat:
            return None
        witness = self.solver.model()
        return sorted(
            self.rank,
            key=lambda a: witness.eval(self.rank[a], model_completion=True).as_long(),
        )

    def forced(self, order):
        """Intersect total orders until no remaining cover can be inverted."""
        common = set(combinations(order, 2))
        while common:
            graph = nx.transitive_reduction(nx.DiGraph(sorted(common)))
            opposite = [self.rank[b] < self.rank[a] for a, b in graph.edges]
            witness = self.solve(z3.Or(opposite))
            if witness is None:
                return sorted(graph.edges), len(common)
            common.intersection_update(combinations(witness, 2))
        return [], 0

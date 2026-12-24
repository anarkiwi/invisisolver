"""Trace alternative producers and conjunctive prerequisites to a fixed point."""

from collections import defaultdict, deque
import json

import networkx as nx
from tqdm import tqdm

from tools import finite_plan


def scoped(arcs):
    """A movement changes room. A local operation requires but cannot produce it."""
    for arc in arcs:
        if not arc.commands and arc.cost:
            continue
        guards = [*arc.rule.get("guards", ()), ["@room", [arc.source], True]]
        effects = arc.rule.get("effects", {}).copy()
        if arc.target != arc.source:
            effects["@room"] = arc.target
        yield dict(arc.rule, guards=guards, effects=effects, commands=arc.commands)


def possible(rule):
    """Discard impossible parameter or joint field intersections."""
    return rule.accepts() and all(v or not yes for _, v, yes in rule.guards.values())


def writes(rule, test):
    """Test one alternative while retaining all of its companion changes."""
    key = test[0]
    if key in rule.effects:
        return finite_plan.matches(rule.effects[key], test)
    if key in rule.deltas:
        domains = {key: finite_plan.word_domain()}
        for field in rule.guards:
            domains[field] = finite_plan.word_domain()
        values = finite_plan.intersect(domains[key], test)
        return rule.preimage([(key, values)], domains) is not None
    return False


class Closure:  # pylint: disable=too-many-instance-attributes
    """An AND/OR graph with separate forward support and backward relevance."""

    def __init__(self, initial, rows):
        self.initial = initial
        self.rows = []
        self.rules = []
        self.index = defaultdict(list)
        for row in rows:
            rule = finite_plan.Relation(row)
            if not possible(rule):
                continue
            for field in rule.effects.keys() | rule.deltas.keys():
                self.index[field].append(len(self.rows))
            self.rows.append(row)
            self.rules.append(rule)
        self.domains, enabled = finite_plan.closure(initial, self.rules)
        self.enabled = set(enabled)
        self.pending = deque()
        self.ids = {}
        self.facts = []
        self.actions = {}

    def require(self, raw):
        """Intern a test before following its writers to break recursive cycles."""
        key = json.dumps(raw, sort_keys=True)
        if key not in self.ids:
            self.ids[key] = len(self.facts)
            self.facts.append({"test": raw})
            self.pending.append(self.ids[key])
        return self.ids[key]

    def expand(self, n):
        """Keep alternative producers separate even when their guards overlap."""
        fact = self.facts[n]
        field = fact["test"][0]
        test = finite_plan.normalize([fact["test"]])[field]
        producers = []
        for i in self.index[field]:
            if not writes(self.rules[i], test):
                continue
            producers.append(i)
            if i not in self.actions:
                row = self.rows[i]
                self.actions[i] = {
                    "requires": [self.require(g) for g in row["guards"]],
                    "enabled": i in self.enabled,
                    **{
                        k: row[k]
                        for k in (
                            "commands",
                            "routine",
                            "pc",
                            "callback",
                            "effects",
                            "deltas",
                            "gaps",
                        )
                        if k in row
                    },
                }
        fact.update(
            boot=finite_plan.matches(self.initial[field], test),
            supported=bool(finite_plan.intersect(self.domains[field], test)),
            producers=producers,
        )

    def trace(self, victory, resets, escapes):
        """A victory conjunction, separate replenishments and one OR per hazard."""
        roots = {
            "victory": [self.require(g) for g in victory],
            "replenish": [self.require(g) for g in resets],
            "escape": [[self.require(g) for g in group] for group in escapes],
        }
        with tqdm(desc="dependency closure", unit="condition") as progress:
            while self.pending:
                self.expand(self.pending.popleft())
                progress.update()
        return {
            "roots": roots,
            "conditions": self.facts,
            "actions": self.actions,
            **self.gaps(),
        }

    def gaps(self):
        """Collapse unsupported cycles and retain leaf conditions without writers."""
        graph = nx.DiGraph()
        for i, fact in enumerate(self.facts):
            if not fact["supported"]:
                graph.add_node(i)
                graph.add_edges_from(
                    (i, j)
                    for p in fact["producers"]
                    for j in self.actions[p]["requires"]
                    if not self.facts[j]["supported"]
                )
        return {
            "unsupported": sorted(graph),
            "unbound": [i for i in graph if not self.facts[i]["producers"]],
            "cycles": [
                sorted(c)
                for c in nx.strongly_connected_components(graph)
                if len(c) > 1 or any(graph.has_edge(i, i) for i in c)
            ],
        }

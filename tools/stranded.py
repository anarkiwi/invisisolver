"""Audit unsatisfied V3 predicates and trace their writers to dispatch roots."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from tools import (
    finite_plan,
    location_events,
    location_ir,
    location_plan,
    transitions,
    victory_slice,
)


def origins(index, actors):
    """Separate literal call paths from callback and actor entry evidence."""
    graph = nx.DiGraph()
    roots = defaultdict(set)
    for owner, fn in index.functions.items():
        graph.add_node(owner)
        for label in index.roots[owner]:
            if label.startswith("callback:"):
                roots["timer"].add(owner)
            elif label.startswith("property:"):
                obj = int(label.split(":")[1])
                roots["actor" if obj in actors else "object"].add(owner)
            elif label != "entry":
                roots["grammar"].add(owner)
        for e in fn["effects"]:
            if e["op"] == "call" and "word" in e["args"][0]:
                graph.add_edge(owner, 2 * e["args"][0]["word"], pc=e["pc"])
    result = defaultdict(dict)
    for kind, nodes in roots.items():
        for dest, path in nx.multi_source_dijkstra_path(graph, sorted(nodes)).items():
            result[dest][kind] = [graph[u][v]["pc"] for u, v in zip(path, path[1:])]
    return result


def wanted(compiler, extra):
    """Collect guard consumers including handlers omitted from room planning."""
    uses = defaultdict(set)
    for row in compiler.rules:
        for field, values, positive in row.get("guards", ()):
            uses[field, json.dumps(values, sort_keys=True), positive].add(
                row["routine"]
            )
    for arc, _, _ in location_events.triggers(compiler):
        for field, values, positive in arc.rule["guards"]:
            uses[field, json.dumps(values, sort_keys=True), positive].add(
                arc.rule["routine"]
            )
    for root, fn in compiler.index.functions.items():
        for guards in fn["guards"].values():
            for pc, truth in guards:
                field, values, positive = victory_slice.predicate(fn, pc, truth)
                if field in compiler.initial:
                    uses[field, json.dumps(values), positive].add(root)
    for field, values, positive in extra:
        uses[field, json.dumps(values), positive].add("goal")
    return uses


def producers(rows):
    """Index definite stores and possible arithmetic writers separately."""
    result = defaultdict(list)
    for row in rows:
        for k in row.get("effects", {}).keys() | row.get("deltas", {}).keys():
            result[k].append(row)
    return result


def writers(rows, test):
    """A write of the wrong literal cannot establish the condition."""
    field = test[0]
    return sorted(
        {
            row.get("routine", 0)
            for row in rows
            if field in row.get("deltas", {})
            or finite_plan.matches(row["effects"][field], test)
        }
    )


def classify(paths, projected, bound):
    """Report missing control independently from an unreachable producer."""
    if bound:
        return "blocked command"
    kinds = set().union(*(p.keys() for p in paths.values()))
    if kinds and all(paths.values()) and kinds <= {"timer", "actor"}:
        return "actor or timer"
    if not projected:
        return "unprojected" if paths else "no direct writer"
    if any(
        path
        for p in paths.values()
        for k, path in p.items()
        if k in ("object", "grammar")
    ):
        return "unbound helper"
    return "unbound writer"


def command_rows(table):
    """Drop unrenderable operations before computing the command closure."""
    for arc in table.arcs:
        if arc.commands or not arc.cost:
            yield dict(
                arc.rule,
                guards=arc.rule["guards"] + [("@room", [arc.source], True)],
                effects=arc.rule.get("effects", {}) | {"@room": arc.target},
            )


class Audit:
    """Cross-reference missing predicates with raw, projected and playable writes."""

    def __init__(self, compiler, table, actors):
        self.compiler = compiler
        self.paths = origins(compiler.index, set(actors))
        self.projected = producers(compiler.rules)
        rows = list(command_rows(table))
        self.commands = producers(rows)
        self.values, _ = finite_plan.closure(compiler.initial | {"@room": 0}, rows)

    def explain(self, raw, readers):
        """Retain dynamic aliases separately from definite write locations."""
        index = self.compiler.index
        field = raw[0]
        test = finite_plan.normalize([raw])[field]
        if finite_plan.intersect(self.values[field], test):
            return None
        literal = writers(self.projected[field], test)
        bound = writers(self.commands[field], test)
        direct = {
            index.sites[key][0]
            for key, value in index.writers.get(field, ())
            if "word" not in value or finite_plan.matches(value["word"], test)
        }
        evidence = {root: self.paths[root] for root in sorted(direct | set(literal))}
        aliases = sorted(
            {
                key
                for pattern in transitions.patterns(field)
                if pattern != field
                for key, _ in index.writers.get(pattern, ())
            }
        )
        return {
            "test": raw,
            "initial": self.compiler.initial[field],
            "readers": sorted(readers, key=str),
            "projected": literal,
            "commands": bound,
            "origins": evidence,
            "aliases": aliases,
            "status": classify(evidence, literal, bound),
        }

    def report(self, extra=()):
        """Report candidates, not a proof of unreachability in the original VM."""
        uses = wanted(self.compiler, extra)
        findings = []
        checked = 0
        fixed = set()
        for (field, encoded, positive), readers in tqdm(
            sorted(uses.items()), desc="guard audit", unit="condition"
        ):
            if field not in self.values or field in self.compiler.index.roles:
                continue
            checked += 1
            if len(self.values[field]) == 1:
                fixed.add(field)
            if row := self.explain((field, json.loads(encoded), positive), readers):
                findings.append(row)
        return {
            "conditions": checked,
            "fixed": sorted(fixed),
            "counts": Counter(r["status"] for r in findings),
            "findings": findings,
        }


def main(argv=None):
    """Print a private story-wide diagnostic without a walkthrough."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--actor", type=int, action="append", default=[])
    parser.add_argument("--without-helpers", action="store_true")
    parser.add_argument("--terminal-pc", dest="output", type=lambda v: int(v, 0))
    parser.add_argument("--limit", type=int, default=10000)
    parser.add_argument("--wait-limit", type=int, default=16)
    args = parser.parse_args(argv)
    coverage = None
    if args.output is None:
        compiler, arcs, _, _ = location_ir.compile_story(args)
        table = location_plan.Table(
            arcs, compiler.initial, compiler.rooms, compiler.boundaries
        )
        extra = []
    else:
        compiler, arcs, _, extra = location_ir.build(args)
        table, coverage = location_ir.discover(args, compiler, arcs)
    result = Audit(compiler, table, args.actor).report(extra)
    if coverage is not None:
        result["frontier"] = coverage
    print(json.dumps(result))


if __name__ == "__main__":
    main()

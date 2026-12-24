"""Trace an output instruction back to guarded writes in static V3 IR."""

import argparse
from collections import defaultdict, deque
import json
from pathlib import Path

from tools import action_sites, dispatch, transitions, world


def _inputs(fn, atom):
    pending = [atom]
    seen = set()
    while pending:
        arg = pending.pop()
        if "input" in arg:
            yield arg["input"]
        if "ref" in arg and arg["ref"] not in seen:
            seen.add(arg["ref"])
            expr = fn["defs"][str(arg["ref"])]
            if isinstance(expr["op"], dict) and "phi" in expr["op"]:
                pending.extend(expr["args"])


def dispatchers(functions, roles):
    """Find routines storing the direct and indirect arguments in parser slots."""
    for root, fn in functions.items():
        stores = defaultdict(set)
        for effect in fn["effects"]:
            op = effect["op"]
            if isinstance(op, dict) and "store_global" in op:
                for index in _inputs(fn, effect["args"][0]):
                    stores[index].add(op["store_global"])
        if all(
            any(roles.get(s) == name for s in stores[n])
            for n, name in [(1, "direct"), (2, "indirect")]
        ):
            for slot in stores[0]:
                yield root, slot


def parser_roles(functions, roles):
    """Recognize the dispatcher storing action, direct and indirect arguments."""
    slots = {slot for _, slot in dispatchers(functions, roles)}
    result = {
        f"global:{s}": name
        for s, name in roles.items()
        if name in ("direct", "indirect")
    }
    if len(slots) == 1:
        result[f"global:{slots.pop()}"] = "action"
    return result


def operand(fn, atom):
    """Retain routine-scoped parameters and call results as tested values."""
    for kind in ("input", "result"):
        if kind in atom:
            return f"{kind}:{atom[kind]}"
    return transitions.source(fn, atom)


def predicate(fn, pc, truth):
    """Normalize literal membership without conflating exclusions with equality."""
    atom = fn["tests"][str(pc)]["value"]
    expr = fn["defs"].get(str(atom.get("ref")), {})
    op = expr.get("op")
    args = expr.get("args", [])
    if op == "zero":
        return operand(fn, args[0]), [0], truth
    if op == "eq_any" and all("word" in a for a in args[1:]):
        return operand(fn, args[0]), [a["word"] for a in args[1:]], truth
    if op == "inside" and "word" in args[1]:
        return transitions.location(expr), [args[1]["word"]], truth
    if op == "attribute":
        return transitions.location(expr), [int(truth)], True
    return operand(fn, atom), [0], not truth


def returns(fn):
    """Keep conditional returns distinct from their fall-through edges."""
    for block, edge in fn["exits"].items():
        pc = fn["blocks"][block][-1]
        test = fn["tests"].get(str(pc))
        if "return" in edge:
            yield pc, edge["return"], [[pc, not test["nonzero"]]] if test else []
        if test and "return" in test["taken"]:
            yield pc, test["taken"]["return"], [[pc, test["nonzero"]]]


class Slice:
    """Candidate producers keyed by their routine and effect or return edge."""

    def __init__(self, ir, roots, fields):
        self.functions, forms, roles = action_sites.handler_index(ir)
        self.roles = parser_roles(self.functions, roles)
        self.roots = {
            k: sorted(set(roots.get(k, ())) | forms.get(k, set()))
            for k in self.functions
        }
        self.fields = fields
        self.writers = defaultdict(list)
        self.sites = {}
        self.actions = defaultdict(list)
        for form in ir["grammar"]["forms"]:
            self.actions[form["action"]].extend(form["templates"])
        for owner, fn in self.functions.items():
            self.index_sites(owner, fn)

    def index_sites(self, owner, fn):
        """Index effects and conditional return alternatives once per routine."""
        for ordinal, e in enumerate(fn["effects"]):
            key = f"{owner}:{e['pc']}"
            if key in self.sites:
                key += f":effect:{ordinal}"
            if target := transitions.location(e):
                self.writers[target].append((key, transitions.update(e)))
            self.sites[key] = (owner, e, [])
        for n, (pc, value, extra) in enumerate(returns(fn)):
            key = f"{owner}:{pc}:return:{n}"
            self.sites[key] = (
                owner,
                {"pc": pc, "op": "return", "args": [value]},
                extra,
            )
            self.writers[f"return:{owner}"].append((key, value))

    def demand(self, owner, field, values=(), include=True):
        """Prune contradictory constants and retain computed writes as candidates."""
        row = {"field": field}
        if values:
            row["in" if include else "not_in"] = values
        if field in self.roles:
            role = self.roles[field]
            row["role"] = role
            if role == "action" and include:
                row["templates"] = {str(v): self.actions.get(v, []) for v in values}
            return row
        if field.startswith("result:"):
            key = f"{owner}:{field.split(':')[1]}"
            effect = self.sites[key][1]
            if effect["op"] != "call" or "word" not in effect["args"][0]:
                row["writers"] = [key]
                return row
            row["call_site"] = key
            field = f"return:{2*effect['args'][0]['word']}"
        if "*" in field:
            row["unresolved_selector"] = True
            return row
        if field in self.fields:
            row["initial"] = self.fields[field]["initial"]
        row["writers"] = [
            key
            for key, value in self.writers.get(field, ())
            if not values or "word" not in value or (value["word"] in values) == include
        ]
        aliases = [
            key
            for pattern in transitions.patterns(field)
            if pattern != field
            for key, _ in self.writers.get(pattern, ())
        ]
        if aliases:
            row["indirect_candidates"] = sorted(set(aliases))
        return row

    def describe(self, key):
        """Separate control dependencies from operands of the selected operation."""
        owner, effect, extra = self.sites[key]
        fn = self.functions[owner]
        guards = []
        for branch, truth in fn["guards"].get(str(effect["pc"]), []) + extra:
            atom = fn["tests"][str(branch)]["value"]
            field, values, include = predicate(fn, branch, truth)
            needs = [
                self.demand(owner, k, values if k == field else (), include)
                for k in sorted(set(transitions.dependencies(fn, [atom])))
            ]
            guards.append(
                {"pc": branch, "nonzero": truth, "reads": needs, "value": atom}
            )
        return {
            **effect,
            "routine": owner,
            "roots": self.roots[owner],
            "guards": guards,
            "data": [
                self.demand(owner, k)
                for k in sorted(set(transitions.dependencies(fn, effect["args"])))
            ],
        }

    def trace(self, output, operation="output"):
        """Close over exact producers to a fixed point, preserving cycles."""
        start = [
            f"{owner}:{output}"
            for owner, fn in self.functions.items()
            for e in fn["effects"]
            if e["pc"] == output and e["op"] == operation
        ]
        if len(start) != 1:
            raise ValueError(f"expected one lifted {operation} instruction")
        graph = self.dependencies(start)
        return {
            "output": start[0],
            "roles": self.roles,
            "sites": graph,
            "definitions": self.definitions(graph),
        }

    def dependencies(self, start):
        """Close arbitrary producer sites under data and control dependencies."""
        pending = deque(start)
        graph = {}
        while pending:
            key = pending.popleft()
            if key in graph:
                continue
            node = graph[key] = self.describe(key)
            for group in [node["data"], *(g["reads"] for g in node["guards"])]:
                for read in group:
                    pending.extend(read.get("writers", ()))
                    if "call_site" in read:
                        pending.append(read["call_site"])
        return graph

    def definitions(self, graph):
        """Retain only referenced expressions, including cyclic phi inputs."""
        defs = {}
        for node in graph.values():
            owner = node["routine"]
            pending_atoms = node["args"] + [g["value"] for g in node["guards"]]
            while pending_atoms:
                atom = pending_atoms.pop()
                if "ref" in atom:
                    ref = str(atom["ref"])
                    if ref not in defs.setdefault(owner, {}):
                        expr = defs[owner][ref] = self.functions[owner]["defs"][ref]
                        pending_atoms.extend(expr["args"])
        return defs


def arguments(description):
    """Common V3 story, terminal instruction and solver parameters."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("story", type=Path)
    parser.add_argument("output", type=lambda v: int(v, 0))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    return parser


def lift(options, *, paths=False):
    """Load the matching static model without any demonstration data."""
    data = options.story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        options.solver,
        options.story,
        data,
        fields,
        ["--handlers", "--paths"] if paths else ["--handlers"],
    )
    return Slice(ir, roots, fields), ir


def main(argv=None):
    """Emit private JSON evidence from a story and a single known output PC."""
    options = arguments(__doc__).parse_args(argv)
    analysis, ir = lift(options)
    report = analysis.trace(options.output)
    print(json.dumps(dict(report, story_sha256=ir["story_sha256"])))


if __name__ == "__main__":
    main()

"""Guarded value flow over V3 SSA operands, calls and return sites."""

from collections import defaultdict
from dataclasses import dataclass
from functools import reduce
from operator import or_

import networkx as nx

SIZE = 1 << 16
ALL = (1 << SIZE) - 1


def rotate(bits, delta):
    """Translate a set of unsigned words with V3 wraparound."""
    delta %= SIZE
    if not delta or bits in (0, ALL):
        return bits
    return ((bits << delta) & ALL) | (bits >> (SIZE - delta))


def predicates(expr):
    """Yield the tested operand and words making a predicate true."""
    op, args = expr["op"], expr["args"]
    if op == "zero":
        yield args[0], 1
    elif op == "eq_any":
        if all("word" in v for v in args[1:]):
            yield args[0], reduce(or_, (1 << v["word"] for v in args[1:]), 0)
        elif len(args) == 2 and "word" in args[0]:
            yield args[1], 1 << args[0]["word"]
    elif op in ("signed_gt", "signed_lt"):
        for i, arg in enumerate(args):
            if "word" in arg:
                pivot = arg["word"] ^ 32768
                less = (op == "signed_lt") == bool(i)
                mask = (1 << pivot) - 1 if less else ALL ^ ((1 << (pivot + 1)) - 1)
                yield args[1 - i], rotate(mask, 32768)


@dataclass(frozen=True)
class Term:
    """A source node translated by delta and restricted at the use site."""

    node: str | None
    delta: int = 0
    mask: int = ALL

    def apply(self, values):
        """Evaluate a transfer on the current source set."""
        return (
            rotate(values[self.node], self.delta) & self.mask
            if self.node
            else self.mask
        )


class Routine:
    """A routine's local namespace and dominating branch conditions."""

    def __init__(self, root, fn, memory):
        self.root = root
        self.fn = fn
        self.versions = {
            (r["pc"], r["cell"]["global"]): r["version"]
            for r in memory.get("reads", [])
            if "global" in r["cell"]
        }
        self.tests = {}
        for pc, test in fn.get("tests", {}).items():
            atom = test["value"]
            expr = fn["defs"].get(str(atom.get("ref")))
            self.tests[int(pc)] = list(predicates(expr)) if expr else [(atom, ALL ^ 1)]

    def identity(self, atom):
        """Keep global reads distinct across intervening memory versions."""
        if "global" not in atom:
            return tuple(atom.items())
        g = atom["global"]
        key = (g.get("at"), g["slot"])
        return ("global", g["slot"], self.versions.get(key, key))

    def mask(self, atom, pc):
        """Intersect necessary outcomes at the given instruction."""
        allowed = ALL
        for test, truth in self.fn.get("guards", {}).get(str(pc), []):
            for other, bits in self.tests[test]:
                if self.identity(other) == self.identity(atom):
                    allowed &= bits if truth else ALL ^ bits
        return allowed

    def term(self, atom, pc):
        """Turn a load, parameter, definition or result into a flow edge."""
        if "word" in atom:
            return Term(None, mask=1 << atom["word"])
        if "global" in atom:
            node = f"global:{atom['global']['slot']}"
        else:
            kind, value = next(iter(atom.items()))
            node = f"{self.root}:{kind}:{value}"
        return Term(node, mask=self.mask(atom, pc))

    def transfer(self, atom, pc):
        """Inline literal translations so guarded counter cycles stay unary."""
        expr = self.fn["defs"].get(str(atom.get("ref")))
        if expr and expr["op"] in ("add", "sub"):
            a, b = expr["args"]
            if expr["op"] == "add" and "word" in a:
                a, b = b, a
            if "word" in b:
                delta = b["word"] if expr["op"] == "add" else -b["word"]
                delta = (delta + 32768) % SIZE - 32768
                arg = self.term(a, expr.get("pc", pc))
                mask = rotate(arg.mask & self.mask(a, pc), delta) & self.mask(atom, pc)
                return Term(arg.node, delta, mask)
        return self.term(atom, pc)


class Flow:
    """Build a union of transfers over direct callers, returns and global writes."""

    def __init__(self, ir):
        self.routines = {
            k: Routine(k, f, ir.get("memory", {}).get(k, {}))
            for k, f in ir["functions"].items()
        }
        self.graph = nx.MultiDiGraph()
        self.values = defaultdict(int)
        self.external = set(ir.get("operators", {}))
        for routine in self.routines.values():
            self.local(routine)
        for root, fn in ir["functions"].items():
            for i, default in enumerate(fn.get("defaults", [])):
                name = f"{root}:input:{i}"
                if i >= 3:
                    self.add(name, Term(None, mask=1 << default))
                elif root in self.external or name not in self.graph:
                    self.add(name, Term(None))

    def add(self, dest, term):
        """Join a literal or add a masked copy edge."""
        self.graph.add_node(dest)
        if term.node:
            self.graph.add_edge(term.node, dest, term=term)
        else:
            self.values[dest] |= term.mask

    def call(self, routine, effect):
        """Bind omitted parameters from the target header."""
        target, *args = effect["args"]
        root = str(2 * target.get("word", 0))
        pc = effect["pc"]
        result = f"{routine.root}:result:{pc}"
        if root not in self.routines:
            self.add(result, Term(None, mask=1 if target.get("word") == 0 else ALL))
            return
        for i, default in enumerate(self.routines[root].fn.get("defaults", [])[:3]):
            actual = args[i] if i < len(args) else {"word": default}
            self.add(f"{root}:input:{i}", routine.transfer(actual, pc))
        self.add(result, Term(root + ":return"))

    def local(self, routine):
        """Index joins and every exit, including conditional returns."""
        fn = routine.fn
        for ref, expr in fn["defs"].items():
            name = f"{routine.root}:ref:{ref}"
            op = expr["op"]
            pc = expr.get("pc")
            if isinstance(op, dict) and "phi" in op:
                for pred, arg in zip(op["phi"], expr["args"], strict=True):
                    self.add(name, routine.transfer(arg, pred))
            else:
                term = routine.transfer({"ref": int(ref)}, pc)
                self.add(name, term if term.node != name else Term(None))
        for effect in fn.get("effects", []):
            if effect["op"] == "call":
                self.call(routine, effect)
        for block, edge in fn.get("exits", {}).items():
            if "return" in edge:
                self.add(
                    routine.root + ":return",
                    routine.transfer(edge["return"], fn["blocks"][block][-1]),
                )
        for pc, test in fn.get("tests", {}).items():
            edge = test.get("taken", {})
            if "return" in edge:
                self.add(
                    routine.root + ":return", routine.transfer(edge["return"], int(pc))
                )

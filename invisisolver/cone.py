"""Find the state that can decide how a story ends, from its compact ZIL alone.

Values are sets of constants, property pointers and address bounds, or TOP, and resolve what
operands name. Each routine is summarised as what its writes, endings and result depend on
in terms of its arguments and its caller's guards, and each call instantiates the summary.
"""

import argparse
from collections import Counter
from dataclasses import dataclass, field
from itertools import product
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from .zil import Atom, Form, Group, GVal, LVal, Program, Text, numbered, read

TOP = None
LIMIT = 48
NONE = frozenset()
IN, RND, ENV, DISP, RESULT = ("IN",), ("RND",), ("ENV",), ("DISP",), ("ret",)
STATE = "GALPM"
ESCAPES = frozenset(("RTRUE", "RFALSE", "RETURN", "AGAIN", "GO", "QUIT", "RESTART", "PRINTR"))
JUMPS = frozenset(("GO", "LABEL"))
ARITHMETIC = {
    "+": lambda a, b: a + b,
    "-": lambda a, b: a - b,
    "*": lambda a, b: a * b,
    "/": lambda a, b: a // b if b else None,
    "MOD": lambda a, b: a % b if b else None,
    "BAND": lambda a, b: a & b,
    "BOR": lambda a, b: a | b,
}
PURE = frozenset((*ARITHMETIC, "EQUAL?", "ZERO?", "G?", "L?", "BTST", "NOT", "PTSIZE"))
OUTPUT = frozenset(("PRINTI", "PRINT", "PRINTD", "PRINTN", "PRINTB", "PRINTC", "CRLF", "NOP"))


def join(left, right):
    """The union of two value sets, or TOP when it is too large."""
    if left is TOP or right is TOP:
        return TOP
    both = left | right
    return both if len(both) <= LIMIT else TOP


def combine(head, left, right):
    """The values of an arithmetic form."""
    if head == "+" and (left is TOP) != (right is TOP):
        known = right if left is TOP else left
        return frozenset(("ptr", v) if isinstance(v, int) else v for v in known)
    if left is TOP or right is TOP or len(left) * len(right) > 4 * LIMIT:
        return TOP
    found = set()
    for a, b in product(left, right):
        if isinstance(a, int) and isinstance(b, int):
            value = ARITHMETIC[head](a, b)
            if value is None:
                return TOP
            found.add(value & 0xFFFF)
        elif head == "+" and isinstance(a, int) != isinstance(b, int):
            found.add(b if isinstance(a, int) else a)
        else:
            return TOP
    return frozenset(found)


def overlap(read_node, target):
    """Whether a write to a target can change what a read node names."""
    if read_node[0] != target[0]:
        return False
    if read_node[0] == "M":
        return read_node[1] < target[2] and target[1] < read_node[2]
    return all(a is None or b is None or a == b for a, b in zip(read_node[1:], target[1:]))


def contains(item, heads, memo):
    """Whether a form has one of the heads anywhere inside it."""
    if not isinstance(item, (Form, Group)):
        return False
    key = (id(item), heads is JUMPS)
    if key not in memo:
        memo[key] = (isinstance(item, Form) and item.head in heads) or any(
            contains(child, heads, memo) for child in item
        )
    return memo[key]


def forms(items):
    """Every form inside the items, outermost first."""
    pending = list(reversed(items))
    while pending:
        item = pending.pop()
        if isinstance(item, (Form, Group)):
            if isinstance(item, Form):
                yield item
            pending.extend(reversed(item))


def interface(program):
    """The globals that a dispatching routine stores from its own arguments."""
    arity = Counter()
    for routine in program.routines.values():
        for form in forms(routine.body):
            if form.head in program.routines and form.head != "GO":
                arity[form.head] = max(arity[form.head], len(form) - 1)
    found = set()
    for name, routine in program.routines.items():
        if not any(form.head == "APPLY" and form[1] != "GO" for form in forms(routine.body)):
            continue
        for form in routine.body:
            if form.head == "SETG" and isinstance(form[2], LVal):
                index = numbered(form[2].name, "L")
                if index is not None and index < arity[name]:
                    found.add(numbered(form[1], "G"))
    return found


@dataclass
class Frame:
    """One routine under analysis: its locals and whether they grew."""

    routine: str
    env: dict = field(default_factory=dict)
    changed: bool = False

    def put(self, index, values, deps):
        """Join values and dependencies into a local."""
        old = self.env.get(index, (NONE, NONE))
        new = (join(old[0], values), old[1] | deps)
        if new != old:
            self.env[index] = new
            self.changed = True


def instantiate(deps, name, arguments, ctx):
    """Replace a routine's argument and guard placeholders with a caller's dependencies."""
    found = set()
    for dep in deps:
        if dep[0] == "par" and dep[1] == name:
            found |= arguments[dep[2]] if dep[2] < len(arguments) else NONE
        elif dep == ("ctx", name):
            found |= ctx
        else:
            found.add(dep)
    return frozenset(found)


class Cone:  # pylint: disable=too-many-instance-attributes
    """Value and dependency analysis of one program.

    With `sound`, a computed call is followed into every routine it can reach. Without it,
    such a call is the player's choice of action: its targets are analysed on their own and
    the globals that carry the action count as input.
    """

    def __init__(self, program, sound=False):
        self.program = program
        self.sound = sound
        self.inputs = set() if sound else interface(program)
        self.globals = {}
        self.returns = {}
        self.entry = {}
        self.spill = NONE
        self.written = set()
        self.roots = ["GO"] if "GO" in program.routines else []
        self.reached = set(self.roots)
        self.changed = False
        self.effects = {}
        self.graph = nx.DiGraph()
        self.sinks = {}
        self.frame = None
        self.text = ""
        self.memo = {}
        words = {program.word(address) for address in program.memory}
        for thing in program.objects.values():
            for data in thing.properties.values():
                words.update(data[i] * 256 + data[i + 1] for i in range(len(data) - 1))
        self.taken = {name for packed, name in program.packed.items() if packed in words}
        self.low = (program.globals or 0) + 480
        self.high = program.static or 0x10000

    def _global(self, number):
        if number not in self.globals:
            base = self.program.globals
            word = None if base is None else self.program.word(base + 2 * number)
            self.globals[number] = TOP if word is None else frozenset((word,))
        return join(self.globals[number], self.spill)

    def _local(self, index):
        if index not in self.frame.env:
            defaults = self.program.routines[self.frame.routine].defaults
            known = index < len(defaults)
            self.frame.env[index] = (frozenset((defaults[index] & 0xFFFF,)) if known else TOP, NONE)
        return self.frame.env[index]

    def _merge(self, table, key, values):
        new = join(table.get(key, NONE), values)
        if new != table.get(key, NONE):
            table[key] = new
            self.changed = True

    def _effect(self, node, deps):
        """Join dependencies into an effect of the routine under analysis."""
        effects = self.effects.setdefault(self.frame.routine, {})
        if not deps <= effects.get(node, NONE) or node not in effects:
            effects[node] = effects.get(node, NONE) | deps
            self.changed = True

    def _write(self, targets, deps):
        for target in targets:
            if target[0] != "G" or target[1] not in self.inputs:
                self._effect(("w", target), deps)

    def _variables(self, item, ctx):
        """The variables an operand names directly or by a computed number."""
        index = numbered(item, "L") if isinstance(item, Atom) else None
        if index is not None:
            return [("loc", index)], NONE
        index = numbered(item, "G") if isinstance(item, Atom) else None
        if index is not None:
            return [("G", index)], NONE
        values, deps = self._ev(item, ctx)
        count = len(self.program.routines[self.frame.routine].defaults)
        if values is TOP or not all(isinstance(v, int) and 0 < v < 256 for v in values):
            return [("G", None)] + [("loc", i) for i in range(count)], deps
        return [("loc", v - 1) if v < 16 else ("G", v - 16) for v in values], deps

    def _load(self, key):
        if key[0] == "loc":
            return self._local(key[1])
        if key[1] is None:
            return TOP, frozenset((key,))
        return self._global(key[1]), frozenset(((DISP if key[1] in self.inputs else key),))

    def _store(self, keys, values, deps):
        for key in keys:
            if key[0] == "loc":
                self._local(key[1])
                self.frame.put(key[1], values, deps)
            elif key[1] is None:
                if join(self.spill, values) != self.spill:
                    self.spill = join(self.spill, values)
                    self.changed = True
            else:
                self._global(key[1])
                self._merge(self.globals, key[1], values)
        self._write([key for key in keys if key[0] == "G"], deps)

    def _objects(self, values):
        if values is TOP:
            return [None]
        found = [v for v in values if isinstance(v, int) and v in self.program.things]
        return found + [None] if any(not isinstance(v, int) for v in values) else found

    def _dynamic(self, number):
        return number is None or None in self.written or number in self.written

    def _data(self, thing, number):
        things = self.program.things
        chosen = things.values() if thing is None else [things[thing]]
        return [t.properties[number] for t in chosen if number in t.properties]

    def _table(self, base, index, width, write=False):
        """The state nodes that a table access touches, and the values it can read."""
        if base is TOP:
            return {("M", self.low, self.high), ("P", None, None)}, TOP
        nodes, values = set(), NONE
        exact = index is not TOP and all(isinstance(i, int) for i in index)
        for token in base:
            if isinstance(token, int) and exact:
                for i in index:
                    cell = (token + width * i) & 0xFFFF
                    values = join(values, self._cell(cell, width, nodes, write))
            elif isinstance(token, int) or token[0] == "ptr":
                start = token if isinstance(token, int) else token[1]
                if start < self.high:
                    nodes.add(("M", max(start, self.low), self.high))
                values = TOP
            else:
                nodes.add(("P", token[1], token[2]))
                if write and token[2] not in self.written:
                    self.written.add(token[2])
                    self.changed = True
                values = join(values, self._property(token, index if exact else TOP, width))
        return nodes, values

    def _cell(self, cell, width, nodes, write):
        program = self.program
        if cell >= self.high:
            word = program.word(cell) if width == 2 else program.byte(cell)
            return TOP if word is None else frozenset((word,))
        if cell < 64:
            nodes.add(ENV)
        elif cell < (program.globals or 0):
            return NONE
        elif program.globals is not None and cell < self.low:
            number = (cell - program.globals) // 2
            nodes.add(("G", number))
            if write:
                self._global(number)
                self._merge(self.globals, number, TOP)
        else:
            nodes.add(("M", cell, cell + width))
        return TOP

    def _property(self, token, index, width):
        if self._dynamic(token[2]):
            return TOP
        found = set()
        for data in self._data(token[1], token[2]):
            offsets = range(len(data)) if index is TOP else [width * i for i in index]
            for offset in offsets:
                if offset + width <= len(data):
                    found.add(int.from_bytes(data[offset : offset + width], "big"))
        return frozenset(found) if len(found) <= LIMIT else TOP

    def _ev(self, item, ctx):  # pylint: disable=too-many-return-statements
        """The values of an item and the nodes they depend on."""
        if isinstance(item, int):
            return frozenset((item & 0xFFFF,)), NONE
        if isinstance(item, Text):
            self.text = str(item)
            return TOP, NONE
        if isinstance(item, GVal):
            thing = self.program.objects.get(item.name)
            if thing is not None:
                return frozenset((thing.number,)), NONE
            number = numbered(item.name, "G")
            return (TOP, NONE) if number is None else self._load(("G", number))
        if isinstance(item, LVal):
            index = numbered(item.name, "L")
            return (TOP, NONE) if index is None else self._local(index)
        if isinstance(item, Atom):
            return self._atom(item), NONE
        head = item.head
        if head in self.program.routines and head != "GO":
            return self._call([head], item[1:], ctx, True)
        if head in PURE:
            return self._pure(item, ctx)
        if head in OUTPUT:
            self._operands(item[1:], ctx)
            return TOP, NONE
        handler = getattr(self, "_h_" + HANDLERS.get(head, ""), None)
        if handler is None:
            raise NotImplementedError(f"{head} in {self.frame.routine}")
        return handler(item, ctx)

    def _atom(self, item):
        if item == "T":
            return frozenset((1,))
        for letter in "AP":
            number = numbered(item, letter)
            if number is not None:
                return frozenset((number,))
        if item in self.program.routines:
            self.taken.add(str(item))
            packed = [p for p, name in self.program.packed.items() if name == item]
            return frozenset(packed) if packed else TOP
        return TOP

    def _operands(self, items, ctx):
        parts = [self._ev(item, ctx) for item in items]
        return [values for values, _ in parts], frozenset().union(*(deps for _, deps in parts))

    def _pure(self, item, ctx):
        values, deps = self._operands(item[1:], ctx)
        if item.head in ARITHMETIC and len(values) == 2:
            return combine(item.head, *values), deps
        return TOP, deps

    def _block(self, statements, ctx):
        values, deps = NONE, NONE
        for statement in statements:
            values, deps = self._ev(statement, ctx)
            if contains(statement, ESCAPES, self.memo):
                ctx = ctx | deps
        return ctx, values, deps

    def _loop(self, statements, ctx):
        while True:
            after, _, _ = self._block(statements, ctx)
            if after == ctx:
                return ctx
            ctx = after

    def _call(self, targets, arguments, ctx, linked):
        parts = [self._ev(argument, ctx) for argument in arguments]
        passed = [deps for _, deps in parts]
        values, deps = NONE, NONE
        for target in targets:
            for index, (value, _) in enumerate(parts):
                self._merge(self.entry, (target, index), value)
            if target not in self.reached:
                self.reached.add(target)
                self.changed = True
            if not linked:
                if target not in self.roots:
                    self.roots.append(target)
                deps |= {DISP}
            for node, found in self.effects.get(target, {}).items() if linked else ():
                found = instantiate(found, target, passed, ctx)
                if node == RESULT:
                    deps |= found
                else:
                    self._effect(node, found)
            values = join(values, self.returns.get(target, NONE))
        return (values if targets else TOP), deps

    def _analyse(self, name):
        """Evaluate a routine until its locals settle."""
        routine = self.program.routines[name]
        frame = self.frame = Frame(name)
        for index, default in enumerate(routine.defaults):
            known = frozenset((default & 0xFFFF,))
            frame.env[index] = (
                join(known, self.entry.get((name, index), NONE)),
                frozenset((("par", name, index),)),
            )
        ctx = frozenset((("ctx", name),))
        while True:
            frame.changed = False
            if any(contains(statement, JUMPS, self.memo) for statement in routine.body):
                self._loop(routine.body, ctx)
            else:
                self._block(routine.body, ctx)
            if not frame.changed:
                break

    def _return(self, values, deps):
        self._merge(self.returns, self.frame.routine, values)
        self._effect(RESULT, deps)

    def _h_cond(self, item, ctx):
        tests, values, out = NONE, NONE, NONE
        for clause in item[1:]:
            tested, deps = self._ev(clause[0], ctx | tests)
            tests |= deps
            after, last, deps = self._block(clause[1:], ctx | tests)
            values = join(values, last if len(clause) > 1 else tested)
            out |= deps | after
        return values, tests | out

    def _h_chain(self, item, ctx):
        deps = NONE
        for operand in item[1:]:
            deps |= self._ev(operand, ctx | deps)[1]
        return TOP, deps

    def _h_block(self, item, ctx):
        start = next(i for i, part in enumerate(item) if isinstance(part, Group))
        return TOP, self._loop(item[start + 1 :], ctx)

    def _h_return(self, item, ctx):
        named = len(item) == 3 and isinstance(item[2], LVal) and numbered(item[2].name, "L") is None
        if len(item) == 1 or named:
            return TOP, NONE
        values, deps = self._ev(item[1], ctx)
        self._return(values, deps | ctx)
        return values, deps

    def _h_constant(self, item, ctx):
        self._operands(item[1:], ctx)
        self._return(frozenset((0 if item.head == "RFALSE" else 1,)), ctx)
        return TOP, NONE

    def _h_skip(self, item, ctx):
        self._operands([part for part in item[1:] if not isinstance(part, (Atom, LVal))], ctx)
        return TOP, NONE

    def _h_end(self, item, ctx):
        key = (self.frame.routine, id(item))
        if key not in self.sinks:
            self.sinks[key] = (("sink", len(self.sinks)), str(item.head), self.text)
        self._effect(self.sinks[key][0], ctx)
        return TOP, NONE

    def _h_store(self, item, ctx):
        keys, selector = self._variables(item[1], ctx)
        values, deps = self._ev(item[2], ctx)
        self._store(keys, values, deps | selector | ctx)
        return values, deps

    def _h_value(self, item, ctx):
        keys, deps = self._variables(item[1], ctx)
        values = NONE
        for key in keys:
            found = self._load(key)
            values, deps = join(values, found[0]), deps | found[1]
        return values, deps

    def _h_bump(self, item, ctx):
        keys, deps = self._variables(item[1], ctx)
        for key in keys:
            deps |= self._load(key)[1]
        deps |= self._operands(item[2:], ctx)[1]
        self._store(keys, TOP, deps | ctx)
        return TOP, deps

    def _h_apply(self, item, ctx):
        if item[1] == "GO":
            return self._call(["GO"], item[2:], ctx, True)
        chosen, deps = self._ev(item[1], ctx)
        if chosen is TOP:
            targets = sorted(self.taken)
        else:
            targets = sorted({self.program.packed[v] for v in chosen if v in self.program.packed})
        values, reads = self._call(targets, item[2:], ctx | deps, self.sound)
        return (TOP if chosen is TOP else values), reads | deps

    def _h_flag(self, item, ctx):
        (things, flags), deps = self._operands(item[1:], ctx)
        flags = [None] if flags is TOP else flags
        nodes = {("A", thing, flag) for thing in self._objects(things) for flag in flags}
        if item.head == "FSET?":
            return TOP, deps | nodes
        self._write(nodes, deps | ctx)
        return TOP, NONE

    def _h_place(self, item, ctx):
        values, deps = self._operands(item[1:], ctx)
        nodes = {("L", thing) for thing in self._objects(values[0])}
        if item.head in ("MOVE", "REMOVE"):
            self._write(nodes, deps | ctx)
            return TOP, NONE
        return TOP, deps | (nodes if item.head in ("LOC", "IN?") else {("L", None)})

    def _h_property(self, item, ctx):
        values, deps = self._operands(item[1:], ctx)
        numbers = [None] if values[1] is TOP else values[1]
        pairs = list(product(self._objects(values[0]), numbers))
        nodes = {("P", thing, number) for thing, number in pairs}
        if item.head == "PUTP":
            for _, number in pairs:
                if number not in self.written:
                    self.written.add(number)
                    self.changed = True
            self._write(nodes, deps | ctx)
            return TOP, NONE
        if item.head == "GETPT":
            return frozenset(("pp", thing, number) for thing, number in pairs), deps
        return self._fixed(pairs, deps, nodes)

    def _fixed(self, pairs, deps, nodes):
        """The values of properties that nothing writes, from their declarations."""
        found = NONE
        for thing, number in pairs:
            if self._dynamic(number):
                return TOP, deps | nodes
            data = self._data(thing, number)
            held = len(self.program.things) if thing is None else 1
            words = [int.from_bytes(d, "big") if len(d) <= 2 else None for d in data]
            words += [self.program.default(number)] * (len(data) < held)
            if None in words:
                return TOP, deps
            found = join(found, frozenset(words))
        return found, deps

    def _h_table(self, item, ctx):
        values, deps = self._operands(item[1:], ctx)
        width = 1 if item.head.endswith("B") else 2
        write = item.head.startswith("PUT")
        nodes, found = self._table(values[0], values[1], width, write)
        if write:
            self._write(nodes, deps | ctx)
            return TOP, NONE
        return found, deps | {n for n in nodes if n[0] != "P" or self._dynamic(n[2])}

    def _h_read(self, item, ctx):
        values, deps = self._operands(item[1:], ctx)
        for base in values:
            nodes, _ = self._table(base, TOP, 1, True)
            self._write(nodes, deps | ctx | {IN})
        return TOP, frozenset((IN,))

    def _h_random(self, item, ctx):
        return TOP, self._operands(item[1:], ctx)[1] | {RND}

    def _h_host(self, _item, _ctx):
        return TOP, frozenset((ENV,))

    def run(self):
        """Solve the values and summaries, then instantiate the summaries of the roots."""
        with tqdm(unit="pass", desc="summaries") as progress:
            while True:
                self.changed = False
                for name in sorted(self.reached):
                    self._analyse(name)
                progress.update()
                if not self.changed:
                    break
        for name in self.roots:
            chosen = NONE if name == "GO" else frozenset((DISP,))
            passed = [chosen] * len(self.program.routines[name].defaults)
            for node, deps in self.effects.get(name, {}).items():
                if node != RESULT:
                    self.graph.add_node(node)
                    found = instantiate(deps, name, passed, chosen)
                    self.graph.add_edges_from((node, dep) for dep in found)
        sites = [node for node in self.graph if node[0] == "w"]
        state = [node for node in self.graph if node[0] in STATE]
        for node in tqdm(state, unit="node", desc="writers"):
            self.graph.add_edges_from((node, site) for site in sites if overlap(node, site[1]))
        return self

    def cone(self, sinks=None):
        """The state nodes that the given endings, or all of them, depend on."""
        chosen = [node for node, *_ in self.sinks.values()] if sinks is None else sinks
        found = set(chosen)
        for node in chosen:
            found |= nx.descendants(self.graph, node)
        return {node for node in found if node[0] in STATE}

    def influence(self, nodes):
        """A graph of state nodes with an edge to each state node that a writer reads."""
        graph = nx.DiGraph()
        graph.add_nodes_from(nodes)
        for node in nodes:
            for site in self.graph.successors(node):
                graph.add_edges_from(
                    (node, n) for n in self.graph.successors(site) if n[0] in STATE
                )
        return graph

    def summary(self):
        """Counts of the state that is read and of the state that endings depend on."""
        state = {node for node in self.graph if node[0] in STATE}
        cone = self.cone()
        parts = nx.strongly_connected_components(self.influence(cone))
        sizes = sorted((len(part) for part in parts), reverse=True)
        return {
            "sound": self.sound,
            "inputs": sorted(self.inputs),
            "routines": {"declared": len(self.program.routines), "reached": len(self.reached)},
            "objects": len(self.program.objects),
            "written": sum(node[0] == "w" for node in self.graph),
            "endings": [
                {
                    "routine": routine,
                    "kind": kind,
                    "text": text[:70],
                    "cone": dict(Counter(n[0] for n in self.cone([node]))),
                }
                for (routine, _), (node, kind, text) in self.sinks.items()
            ],
            "read": dict(Counter(node[0] for node in state)),
            "cone": dict(Counter(node[0] for node in cone)),
            "cone_nodes": sorted(cone, key=str),
            "components": {"count": len(sizes), "largest": sizes[:10]},
        }


HANDLERS = {
    "COND": "cond",
    "AND": "chain",
    "OR": "chain",
    "REPEAT": "block",
    "PROG": "block",
    "RETURN": "return",
    "RTRUE": "constant",
    "RFALSE": "constant",
    "PRINTR": "constant",
    "AGAIN": "skip",
    "GO": "skip",
    "LABEL": "skip",
    "QUIT": "end",
    "RESTART": "end",
    "SET": "store",
    "SETG": "store",
    "SET-VAR": "store",
    "VALUE": "value",
    "INC": "bump",
    "DEC": "bump",
    "IGRTR?": "bump",
    "DLESS?": "bump",
    "APPLY": "apply",
    "FSET?": "flag",
    "FSET": "flag",
    "FCLEAR": "flag",
    "LOC": "place",
    "IN?": "place",
    "FIRST?": "place",
    "NEXT?": "place",
    "MOVE": "place",
    "REMOVE": "place",
    "GETP": "property",
    "PUTP": "property",
    "GETPT": "property",
    "GET": "table",
    "GETB": "table",
    "PUT": "table",
    "PUTB": "table",
    "READ": "read",
    "RANDOM": "random",
    "SAVE": "host",
    "RESTORE": "host",
    "VERIFY": "host",
}


def main():
    """Write the summary of a ZIL file as JSON."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("zil", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--sound", action="store_true", help="follow computed calls")
    args = parser.parse_args()
    program = Program(read(args.zil.read_text(encoding="utf8")))
    summary = Cone(program, args.sound).run().summary()
    args.output.write_text(json.dumps(summary, indent=1) + "\n", encoding="utf8")
    print(json.dumps({k: v for k, v in summary.items() if k != "cone_nodes"}, indent=1))


if __name__ == "__main__":
    main()

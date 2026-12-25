"""Compile lifted V3 control flow into reusable, guarded Z3 state transformers."""

from collections import defaultdict
from dataclasses import dataclass, field
from operator import add, sub, mul, and_, or_, invert
import networkx as nx
import z3

from tools.symbolic_memory import Memory

WORD = z3.BitVecSort(16)
ENTRY = z3.Array("entry", WORD, z3.BitVecSort(8))
PARAMS = tuple(z3.BitVec(f"arg{i}", 16) for i in range(3))
ARITHMETIC = {"add": add, "sub": sub, "mul": mul, "and": and_, "or": or_, "not": invert}
ARITHMETIC["choose"] = lambda number, local, value, old: z3.If(
    number & 255 == local, value, old
)
TESTS = {
    "zero": lambda a: a == 0,
    "eq_any": lambda a, *others: z3.Or(*[a == b for b in others]),
    "signed_gt": lambda a, b: a > b,
    "signed_lt": lambda a, b: a < b,
    "has_bits": lambda a, b: a & b == b,
}


def word(value):
    """Wrap a concrete value to a story word."""
    return z3.BitVecVal(value, 16)


def calculate(memory, state, op, args):
    """Return a word and its definedness constraints."""
    if op in ARITHMETIC:
        return ARITHMETIC[op](*args), []
    if op in TESTS:
        return z3.If(TESTS[op](*args), word(1), word(0)), []
    if op in ("signed_div", "signed_mod"):
        a, b = args
        return (a / b if op == "signed_div" else z3.SRem(a, b)), [b != 0]
    return memory.load(state, op, args)


@dataclass
class Frame:
    """SSA values available under a single reachability condition."""

    live: z3.BoolRef
    env: dict

    def require(self, *terms):
        """Conjoin local proof obligations."""
        if terms:
            self.live = z3.simplify(z3.And(self.live, *terms))

    def read(self, memory, atom):
        """Use the memory snapshot taken at the original load PC."""
        if "word" in atom:
            return word(atom["word"])
        if "global" in atom:
            load = atom["global"]
            return memory.read(self.env["at", load["at"]], f"global:{load['slot']}")
        return self.env[next(iter(atom.items()))]


def merge(frames):
    """Join mutually exclusive edges using one branch choice for every value."""
    result, *rest = frames
    for frame in rest:
        joined = {}
        for key in result.env.keys() & frame.env.keys():
            a, b = result.env[key], frame.env[key]
            joined[key] = a if a.eq(b) else z3.If(frame.live, b, a)
        result = Frame(z3.Or(result.live, frame.live), joined)
    return result


@dataclass
class Summary:
    """Normal completion, returned memory and value, and unsupported prefixes."""

    live: z3.BoolRef
    memory: z3.ArrayRef
    result: z3.BitVecRef
    gap: z3.BoolRef

    def bind(self, state, args, defaults):
        """Substitute one correlated argument tuple and caller memory."""
        actual = args + [word(x) for x in defaults[len(args) : 3]]
        pairs = [(ENTRY, state), *zip(PARAMS, actual)]
        return Summary(
            *(
                z3.substitute(expr, *pairs)
                for expr in (self.live, self.memory, self.result, self.gap)
            )
        )


def structure(fn):
    """Order basic blocks and index definitions and effects by instruction."""
    graph = nx.DiGraph()
    graph.add_node(fn["entry"])
    for block, pcs in fn["blocks"].items():
        edges = [fn["exits"][block]]
        test = fn["tests"].get(str(pcs[-1]))
        if test:
            edges.append(test["taken"])
        for edge in edges:
            if "pc" in edge:
                graph.add_edge(int(block), edge["pc"])
    operations = defaultdict(list)
    for key, expr in sorted(fn["defs"].items(), key=lambda item: int(item[0])):
        operations[expr["pc"]].append((int(key), expr))
    for effect in fn["effects"]:
        operations[effect["pc"]].append((None, effect))
    return graph, operations


class Compiler:
    """Memoize summaries by routine, prefix boundary and remaining call depth."""

    def __init__(self, model, unroll=0):
        self.memory = Memory(model["fields"])
        self.functions = model["functions"]
        self.unroll = unroll
        self.cache = {}
        self.unsupported = set()

    def summary(self, root, depth, through=None):
        """Compile a full routine or its first prefix ending at a write."""
        key = (root, depth, through)
        if key not in self.cache:
            self.cache[key] = Routine(
                self, self.functions[str(root)], depth, through
            ).run()
        return self.cache[key]

    def invoke(self, state, args, depth):
        """Apply a direct call or flag an unresolved invocation."""
        address = z3.simplify(args[0])
        if not z3.is_bv_value(address):
            raise NotImplementedError("indirect call")
        root = address.as_long() * 2
        if not root:
            return Summary(z3.BoolVal(True), state, word(0), z3.BoolVal(False))
        if not depth or str(root) not in self.functions:
            raise NotImplementedError(f"unexpanded call {root}")
        return self.summary(root, depth - 1).bind(
            state, args[1:], self.functions[str(root)]["defaults"]
        )


@dataclass
class Paths:
    """Pending, completed and incomplete paths through one routine."""

    pending: dict = field(default_factory=lambda: defaultdict(list))
    done: list = field(default_factory=list)
    gaps: list = field(default_factory=list)


class Routine:
    """Translate the acyclic layers of a bounded control flow graph."""

    def __init__(self, compiler, fn, depth, through):
        self.compiler = compiler
        self.fn = fn
        self.depth = depth
        self.through = through
        graph, self.ops = structure(fn)
        if through is not None:
            block = next(int(k) for k, v in fn["blocks"].items() if through in v)
            graph = graph.subgraph(nx.ancestors(graph, block) | {block})
        order = reversed(list(nx.dfs_postorder_nodes(graph, fn["entry"])))
        self.rank = {pc: i for i, pc in enumerate(order)}
        self.paths = Paths()

    def call(self, frame, args):
        """Propagate the caller condition into any callee coverage gap."""
        bound = self.compiler.invoke(frame.env["memory"], args, self.depth)
        self.paths.gaps.append(z3.And(frame.live, bound.gap))
        frame.require(bound.live)
        frame.env["memory"] = bound.memory
        return bound.result

    def execute(self, frame, pc):
        """Evaluate one instruction, including any associated result store."""
        memory = self.compiler.memory
        frame.env["at", pc] = frame.env["memory"]
        for ref, expr in self.ops[pc]:
            op = expr["op"]
            if isinstance(op, dict) and "phi" in op:
                continue
            args = [frame.read(memory, a) for a in expr["args"]]
            if ref is not None:
                result, checks = calculate(memory, frame.env["memory"], op, args)
                frame.env["ref", ref] = z3.simplify(result)
                frame.require(*checks)
            elif op == "call":
                frame.env["result", pc] = self.call(frame, args)
            elif op != "output":
                frame.env["memory"], checks = memory.store(
                    frame.env["memory"], op, args
                )
                frame.require(*checks)

    def route(self, frame, edge, pc, layer):
        """Select all phi operands using the same predecessor."""
        if z3.is_false(frame.live):
            return
        if "return" in edge and self.through is None:
            frame.env["return"] = frame.read(self.compiler.memory, edge["return"])
            self.paths.done.append(frame)
        elif "pc" in edge and edge["pc"] in self.rank:
            dest = edge["pc"]
            updates = {}
            for ref, expr in self.ops[dest]:
                if isinstance(expr["op"], dict) and "phi" in expr["op"]:
                    atom = expr["args"][expr["op"]["phi"].index(pc)]
                    updates["ref", ref] = frame.read(self.compiler.memory, atom)
            frame.env.update(updates)
            self.paths.pending[layer, dest].append(frame)

    def block(self, frame, block, layer):
        """Split on the actual test polarity and route both outcomes."""
        pcs = self.fn["blocks"][str(block)]
        for pc in pcs:
            try:
                self.execute(frame, pc)
            except NotImplementedError as exc:
                self.compiler.unsupported.add((pc, str(exc)))
                self.paths.gaps.append(frame.live)
                return
            if pc == self.through:
                frame.env["return"] = word(0)
                self.paths.done.append(frame)
                return
        pc = pcs[-1]
        edge = self.fn["exits"][str(block)]
        test = self.fn["tests"].get(str(pc))
        if test:
            taken = frame.read(self.compiler.memory, test["value"]) != 0
            if not test["nonzero"]:
                taken = z3.Not(taken)
            branch = Frame(frame.live, frame.env.copy())
            branch.require(taken)
            frame.require(z3.Not(taken))
            self.forward(branch, test["taken"], block, pc, layer)
        self.forward(frame, edge, block, pc, layer)

    def forward(self, frame, edge, block, pc, layer):
        """Charge one layer for each back edge."""
        if (
            "pc" in edge
            and self.rank.get(edge["pc"], len(self.rank)) <= self.rank[block]
        ):
            layer += 1
        self.route(frame, edge, pc, layer)

    def run(self):
        """Return a formula for every modeled completion and a separate gap condition."""
        env = {"memory": ENTRY}
        defaults = self.fn["defaults"]
        env.update(
            {
                ("input", i): PARAMS[i] if i < 3 else word(x)
                for i, x in enumerate(defaults)
            }
        )
        header = self.fn["entry"] - 1 - 2 * len(defaults)
        self.route(Frame(z3.BoolVal(True), env), {"pc": self.fn["entry"]}, header, 0)
        for layer in range(self.compiler.unroll + 1):
            for block in self.rank:
                frames = self.paths.pending.pop((layer, block), [])
                if frames:
                    self.block(merge(frames), block, layer)
            if not self.paths.pending:
                break
        self.paths.gaps.extend(
            frame.live for frames in self.paths.pending.values() for frame in frames
        )
        result = (
            merge(self.paths.done) if self.paths.done else Frame(z3.BoolVal(False), env)
        )
        return Summary(
            result.live,
            result.env["memory"],
            result.env.get("return", word(0)),
            z3.Or(*self.paths.gaps),
        )

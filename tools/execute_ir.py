"""Specialize lifted SSA paths to concrete prompt memory and call arguments."""

from collections import defaultdict
from dataclasses import dataclass, field

from tools import symbolic, transitions


def signed(n):
    """Interpret a wrapping V3 word as signed."""
    return n - 65536 if n >= 32768 else n


def draw(stream, operand):
    """Advance the dfrotz stream carried by an isolated prompt (src/frotz.rs)."""
    if stream is None:
        raise NotImplementedError("random")
    initial, state, period, index = stream
    limit = signed(operand)
    if limit <= 0:
        seed = -limit
        stream[1:] = [seed or initial, seed if seed < 1000 else 0, 0]
        return 0
    if period:
        stream[3] = (index + 1) % period
        sample = index
    else:
        stream[1] = (state * 22_695_477 + 1) & 0xFFFFFFFF
        sample = (stream[1] >> 16) & 32767
    return 1 + sample % limit


def evaluate(memory, op, args):
    """Apply V3 arithmetic with truncation towards zero."""
    if op in symbolic.ARITHMETIC:
        return symbolic.ARITHMETIC[op](*args) & 65535
    if op == "eq_any":
        return int(args[0] in args[1:])
    if op in symbolic.TESTS:
        operands = map(signed, args) if op.startswith("signed_") else args
        return int(symbolic.TESTS[op](*operands))
    if op in ("signed_div", "signed_mod"):
        a, b = map(signed, args)
        if not b:
            raise NotImplementedError("division by zero")
        q = abs(a) // abs(b)
        if (a < 0) != (b < 0):
            q = -q
        return (q if op == "signed_div" else a - q * b) & 65535
    return memory.load(op, args)


def read(env, atom):
    """Resolve a value at the instruction that originally read it."""
    if "word" in atom:
        return atom["word"]
    if "global" in atom:
        source = atom["global"]
        key = (source["at"], source["slot"])
    else:
        key = next(iter(atom.items()))
    if env.get(key) is None:
        raise NotImplementedError(f"unbound {key}")
    return env[key]


class Routine:
    """Group lifted definitions by instruction and incoming block edge."""

    def __init__(self, fn):
        self.fn = fn
        self.loads = defaultdict(set)
        self.phis = defaultdict(list)
        self.ops = defaultdict(list)
        for name, pc in transitions.reads(fn):
            if name.startswith("global:"):
                self.loads[pc].add(int(name.split(":")[1]))
        _, ops = symbolic.structure(fn)
        for pc, rows in ops.items():
            for ref, expr in rows:
                op = expr["op"]
                if isinstance(op, dict) and "phi" in op:
                    self.phis[pc].append(
                        (ref, dict(zip(op["phi"], expr["args"], strict=True)))
                    )
                elif op != "output":
                    self.ops[pc].append((ref, expr))

    def continuation(self, pc):
        """Return the fall-through edge of a single-command iteration."""
        block, pcs = next((k, v) for k, v in self.fn["blocks"].items() if pc in v)
        return self.fn["exits"][block]["pc"], pcs[-1]

    def enter(self, env, block, previous):
        """Read all incoming phi operands before assigning any join results."""
        updates = {}
        for ref, edges in self.phis.get(block, ()):
            atom = edges.get(previous)
            try:
                updates["ref", ref] = read(env, atom) if atom else None
            except NotImplementedError:
                updates["ref", ref] = None
        env.update(updates)


@dataclass
class Trace:
    """Call, store and scheduled object instruction provenance."""

    calls: list = field(default_factory=list)
    writes: list = field(default_factory=list)
    events: list = field(default_factory=list)
    random: bool = False


class Execution:
    """One correlated path with private state, ordered effects and call sites."""

    def __init__(self, program, memory):
        self.program = program
        self.memory = memory
        self.trace = Trace()
        self.callback = None
        self.clock = None
        self.rng = None
        self.remaining = 1_000_000

    def step(self, root, routine, env, pc):
        """Snapshot global loads before a same-PC effect or nested call."""
        self.remaining -= 1
        if self.remaining < 0:
            raise NotImplementedError("instruction budget")
        for slot in routine.loads.get(pc, ()):
            env[pc, slot] = self.memory.read(f"global:{slot}")
        for ref, expr in routine.ops.get(pc, ()):
            args = [read(env, a) for a in expr["args"]]
            op = expr["op"]
            if ref is not None:
                env["ref", ref] = evaluate(self.memory, op, args)
            elif op == "random":
                self.trace.random = True
                env["result", pc] = draw(self.rng, args[0])
            elif op == "call":
                target = args[0] * 2
                self.trace.calls.append((pc, target))
                parent = self.callback
                if root == self.clock:
                    self.callback = target
                env["result", pc] = self.call(target, args[1:]) if target else 0
                self.callback = parent
            else:
                self.memory.store(op, args)
                self.trace.writes.append((root, pc))
                if self.callback and op in (
                    "set_attribute",
                    "clear_attribute",
                    "remove",
                    "move",
                ):
                    self.trace.events.append((self.callback, pc))

    def call(self, root, args):
        """Initialize omitted parameters from the actual routine header."""
        try:
            fn = self.program[root].fn
        except KeyError as exc:
            raise NotImplementedError(f"opaque:{root}") from exc
        env = {
            ("input", i): args[i] if i < len(args) else v
            for i, v in enumerate(fn["defaults"])
        }
        return self.path(root, env, fn["entry"], root)

    def path(self, root, env, block, previous, stop=None):
        """Follow one successor per branch, stopping at the next parser iteration."""
        routine = self.program[root]
        fn = routine.fn
        while block != stop:
            routine.enter(env, block, previous)
            pcs = fn["blocks"][str(block)]
            for pc in pcs:
                self.step(root, routine, env, pc)
            previous = pcs[-1]
            test = fn["tests"].get(str(previous))
            edge = fn["exits"][str(block)]
            if test and bool(read(env, test["value"])) == test["nonzero"]:
                edge = test["taken"]
            if "return" in edge:
                return read(env, edge["return"])
            if "pc" not in edge:
                raise NotImplementedError(f"exit:{previous}")
            block = edge["pc"]
        return None

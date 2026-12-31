"""Z3 terms for one V3 instruction and its machine state."""

from operator import add, and_, mul, or_, sub, truediv

import z3


def word(n):
    """A Z-machine word."""
    return z3.BitVecVal(n, 16)


def wide(n):
    """Byte PC or stack index."""
    return z3.BitVecVal(n, 32)


def extend(value):
    """Store a word in a stack slot wide enough for a return address."""
    return z3.ZeroExt(16, value)


def low(value):
    """Low word of a stack slot."""
    return z3.Extract(15, 0, value)


def state():
    """Memory, stack, frame base, top, RNG state, counting period and index."""
    return [
        z3.Array("memory", z3.BitVecSort(16), z3.BitVecSort(8)),
        z3.Array("stack", z3.BitVecSort(32), z3.BitVecSort(32)),
        *z3.BitVecs("base top seed", 32),
        *z3.BitVecs("period index", 16),
    ]


class Machine:  # pylint: disable=too-many-instance-attributes
    """Build a single transition from the instruction operands and current state."""

    def __init__(self, program):
        self.program = program
        self.ir = program.ir
        (
            self.memory,
            self.stack,
            self.base,
            self.top,
            self.seed,
            self.period,
            self.index,
        ) = program.state
        self.guards = []

    def fields(self):
        """Arguments of the successor relation."""
        return (
            self.memory,
            self.stack,
            self.base,
            self.top,
            self.seed,
            self.period,
            self.index,
        )

    def require(self, term):
        """Exclude invalid transitions."""
        self.guards.append(term)

    def fresh(self, name):
        """An auxiliary variable constrained by the instruction."""
        return self.program.variable(name, 16)

    def byte(self, address):
        """Zero-extended byte with wrapping V3 addressing."""
        size = len(self.ir["initial_memory"]["bytes"])
        if size < 65536:
            self.require(z3.ULT(address, word(size)))
        return z3.ZeroExt(8, z3.Select(self.memory, address))

    def word(self, address):
        """Big-endian word."""
        return (self.byte(address) << 8) | self.byte(address + 1)

    def set_byte(self, address, value):
        """Only dynamic memory is writable."""
        self.require(z3.ULT(address, word(self.ir["initial_memory"]["static_base"])))
        self.memory = z3.Store(self.memory, address, z3.Extract(7, 0, value))

    def set_word(self, address, value):
        """Write both bytes of a word."""
        self.set_byte(address, z3.LShR(value, 8))
        self.set_byte(address + 1, value)

    def _address(self, number):
        return self.ir["initial_memory"]["globals"] + 2 * (number - 16)

    def _stack(self, index, value):
        self.stack = z3.Store(self.stack, index, value)

    def read(self, number, pop=False):
        """Variable zero is a stack operation only in direct addressing."""
        if number == 0:
            self.require(z3.UGT(self.top, self.base + 15))
            result = low(self.stack[self.top - 1])
            if pop:
                self.top = self.top - 1
            return result
        if number <= 15:
            return low(self.stack[self.base + number - 1])
        return self.word(self._address(number))

    def address_source(self, source):
        """Read an address term before processing operand pops."""
        if "stack" in source:
            return low(self.stack[self.top - 1 - source["stack"]])
        return self.read(source["variable"])

    def operand(self, op):
        """Read one operand in evaluation order."""
        if "variable" in op:
            return self.read(op["variable"], True)
        return word(op.get("small", op.get("large")))

    def write(self, number, value, push=False):
        """Assign a variable or change the top of the stack."""
        if number >= 16:
            self.set_word(self._address(number), value)
        elif number:
            self._stack(self.base + number - 1, extend(value))
        elif push:
            self._stack(self.top, extend(value))
            self.top = self.top + 1
        else:
            self.require(z3.UGT(self.top, self.base + 15))
            self._stack(self.top - 1, extend(value))

    def indirect(self, number):
        """Indirect reads leave the stack height unchanged."""
        self.require(z3.ULE(number, 255))
        self.require(z3.Or(number != 0, z3.UGT(self.top, self.base + 15)))
        index = z3.If(number == 0, self.top - 1, self.base + extend(number) - 1)
        loc = self._address(number)
        return z3.If(
            z3.ULT(number, 16),
            low(self.stack[index]),
            z3.Concat(self.memory[loc], self.memory[loc + 1]),
        )

    def call(self, ins, args):
        """Save caller context. Callee defaults are filled at the routine entry."""
        self._stack(self.top, self.base)
        self._stack(self.top + 1, wide(ins["next"]))
        self._stack(self.top + 2, wide(ins["store"]))
        self.base = self.top + 3
        for i, arg in enumerate(args):
            self._stack(self.base + i, extend(arg))
        self.top = self.base + 15

    def defaults(self, values, arity):
        """Unpassed V3 locals have defaults in the routine header."""
        for i, value in enumerate(values):
            at = self.base + i
            self._stack(at, z3.If(z3.UGT(arity, i), self.stack[at], wide(value)))

    def leave(self, value):
        """Restore the caller and deliver the result to its original store operand."""
        self.require(z3.UGE(self.base, 3))
        self.top = self.base - 3
        pc = self.stack[self.top + 1]
        dest = low(self.stack[self.top + 2])
        self.base = self.stack[self.top]
        addr = self._address(dest)
        mem = z3.Store(self.memory, addr, z3.Extract(15, 8, value))
        mem = z3.Store(mem, addr + 1, z3.Extract(7, 0, value))
        local = z3.ULT(dest, 16)
        self.memory = z3.If(local, self.memory, mem)
        at = z3.If(dest == 0, self.top, self.base + extend(dest) - 1)
        self.stack = z3.If(local, z3.Store(self.stack, at, extend(value)), self.stack)
        self.top = z3.If(dest == 0, self.top + 1, self.top)
        return pc

    def draw(self, limit):
        """Match the seeded and counting modes of dezorkify's Random."""
        counting = self.period != 0
        new = self.seed * 22695477 + 1
        draw = z3.If(counting, self.index, low(z3.LShR(new, 16)) & 0x7FFF)
        self.index = z3.If(
            z3.And(limit > 0, counting), z3.URem(self.index + 1, self.period), word(0)
        )
        small = z3.And(limit < 0, z3.ULT(-limit, 1000))
        self.period = z3.If(limit > 0, self.period, z3.If(small, -limit, word(0)))
        reset = z3.If(
            limit == 0, wide(self.program.seed), z3.If(small, self.seed, extend(-limit))
        )
        self.seed = z3.If(limit > 0, z3.If(counting, self.seed, new), reset)
        return z3.If(limit > 0, z3.URem(draw, limit) + 1, word(0))


_BINARY = {
    "add": add,
    "sub": sub,
    "mul": mul,
    "div": truediv,
    "mod": z3.SRem,
    "or": or_,
    "and": and_,
}


def arithmetic(vm, op, args):
    """Word arithmetic and array loads."""
    if op == "load":
        return vm.indirect(args[0])
    if op == "random":
        return vm.draw(args[0])
    x, y = args
    if op in {"div", "mod"}:
        vm.require(y != 0)
    if op == "loadw":
        return vm.word(x + 2 * y)
    if op == "loadb":
        return vm.byte(x + y)
    return _BINARY[op](x, y)


def predicate(op, args):
    """Branch conditions use signed comparison on two's-complement words."""
    x, *rest = args
    if op == "je":
        return z3.Or([x == a for a in rest])
    if op == "jz":
        return x == 0
    if op == "test":
        return x & rest[0] == rest[0]
    if op == "jl":
        return x < rest[0]
    return x > rest[0]


def update(vm, op, args):
    """Stores and indirect increment/decrement instructions."""
    if op == "storew":
        vm.set_word(args[0] + 2 * args[1], args[2])
    elif op == "storeb":
        vm.set_byte(args[0] + args[1], args[2])
    elif op == "push":
        vm.write(0, args[0], True)
    else:
        if not z3.is_bv_value(args[0]):
            raise ValueError(f"unresolved indirect destination in {op}")
        dest = args[0].as_long()
        if op == "store":
            vm.write(dest, args[1])
        else:
            inc = op.startswith("inc")
            value = vm.read(dest) + (1 if inc else -1)
            vm.write(dest, value)
            if op.endswith("_chk"):
                return value > args[1] if inc else value < args[1]
    return None

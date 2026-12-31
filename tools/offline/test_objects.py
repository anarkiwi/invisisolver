"""V3 symbolic object operations on a synthetic tree and property list."""

from types import SimpleNamespace

import pytest
import z3

from tools.offline.objects import lower
from tools.offline.state import Machine, state, word


@pytest.fixture(name="vm")
def machine_fixture():
    """Object 1 owns 2, 3, 4 in order. Object 5 owns 6."""
    image = bytearray(256)
    image[70:72] = bytes.fromhex("12 34")
    image[132:135] = bytes([2, 0, 230])
    image[139:141] = bytes([1, 3])
    image[148:150] = bytes([1, 4])
    image[157] = 1
    image[168] = 6
    image[175] = 5
    image[230:240] = bytes.fromhex("01 80 00 56 11 22 33 05 44 00")
    ir = {
        "initial_memory": {"objects": 64, "static_base": 240, "bytes": image},
        "objects": [{} for _ in range(6)],
    }
    fields = state()
    fields[0] = z3.K(z3.BitVecSort(16), z3.BitVecVal(0, 8))
    for index, value in enumerate(image):
        if value:
            fields[0] = z3.Store(fields[0], index, value)
    return Machine(
        SimpleNamespace(
            ir=ir,
            state=fields,
            variable=lambda name, width: z3.FreshConst(z3.BitVecSort(width), name),
        )
    )


def _run(vm, op, *args):
    return lower(vm, op, [word(n) if isinstance(n, int) else n for n in args])


def _prove(vm, *expected):
    solver = z3.Solver()
    solver.add(*vm.guards)
    assert solver.check() == z3.sat
    solver.add(z3.Not(z3.And(*expected)))
    assert solver.check() == z3.unsat


def test_detach(vm):
    """Splicing out an interior node must preserve the rest of the chain."""
    _run(vm, "remove_obj", 3)
    head, has_child = _run(vm, "get_child", 1)
    second, has_next = _run(vm, "get_sibling", 2)
    last, has_more = _run(vm, "get_sibling", 4)
    _prove(
        vm,
        head == 2,
        has_child,
        second == 4,
        has_next,
        last == 0,
        z3.Not(has_more),
        _run(vm, "get_parent", 3)[0] == 0,
        _run(vm, "get_sibling", 3)[0] == 0,
    )


def test_move(vm):
    """Moving a head changes both lists, even if reinserted into the same parent."""
    _run(vm, "insert_obj", 2, 5)
    _run(vm, "insert_obj", 2, 5)
    _prove(
        vm,
        _run(vm, "get_child", 1)[0] == 3,
        _run(vm, "get_child", 5)[0] == 2,
        _run(vm, "jin", 2, 5)[1],
        _run(vm, "get_sibling", 2)[0] == 6,
    )


def test_attributes(vm):
    """The high bit of each byte comes first and clearing preserves its neighbors."""
    _run(vm, "set_attr", 1, 8)
    _run(vm, "set_attr", 1, 9)
    _run(vm, "set_attr", 1, 31)
    _run(vm, "clear_attr", 1, 8)
    _prove(
        vm,
        vm.byte(127) == 64,
        vm.byte(129) == 1,
        _run(vm, "test_attr", 1, 9)[1],
        z3.Not(_run(vm, "test_attr", 1, 8)[1]),
    )


def test_inert_operands(vm):
    """The null object, detached objects and out-of-range attributes do not modify memory."""
    before = vm.memory
    _run(vm, "insert_obj", 0, 500)
    _run(vm, "insert_obj", 500, 0)
    _run(vm, "remove_obj", 5)
    _run(vm, "set_attr", 1, 32)
    _run(vm, "set_attr", 0, 1)
    _run(vm, "put_prop", 0, 5, 42)
    _prove(
        vm,
        vm.memory == before,
        _run(vm, "jin", 0, 0)[1],
        z3.Not(_run(vm, "test_attr", 1, 32)[1]),
        _run(vm, "get_prop", 0, 4)[0] == 0,
        _run(vm, "get_prop_len", 0)[0] == 0,
        _run(vm, "get_next_prop", 0, 5)[0] == 0,
    )


def test_properties(vm):
    """Name words precede the list. Properties may span more than one word."""
    _prove(
        vm,
        _run(vm, "get_next_prop", 1, 0)[0] == 22,
        _run(vm, "get_next_prop", 1, 22)[0] == 5,
        _run(vm, "get_next_prop", 1, 5)[0] == 0,
        _run(vm, "get_prop_len", 234)[0] == 3,
        _run(vm, "get_prop_addr", 1, 22)[0] == 234,
        _run(vm, "get_prop_addr", 1, 4)[0] == 0,
        _run(vm, "get_prop", 1, 4)[0] == 0x1234,
    )


def test_live_properties(vm):
    """Byte writes truncate and long properties keep data after the first word."""
    _run(vm, "put_prop", 1, 5, 0x9876)
    _run(vm, "put_prop", 1, 22, 0xABCD)
    _prove(
        vm,
        _run(vm, "get_prop", 1, 5)[0] == 0x76,
        _run(vm, "get_prop", 1, 22)[0] == 0xABCD,
        vm.byte(236) == 0x33,
        vm.byte(239) == 0,
    )


@pytest.mark.parametrize(
    "op,args", [("get_next_prop", (1, 4)), ("put_prop", (1, 4, 3))]
)
def test_missing_property_fault(vm, op, args):
    """These instructions require a property already in the list."""
    _run(vm, op, *args)
    solver = z3.Solver()
    solver.add(*vm.guards)
    assert solver.check() == z3.unsat


def test_invalid_opcode(vm):
    """Unexpected instructions cannot be silently treated as writes."""
    with pytest.raises(ValueError):
        _run(vm, "noop")


def test_symbolic_property(vm):
    """A symbolic property number selects exactly its own data in the list."""
    number = vm.fresh("property")
    addr, _ = _run(vm, "get_prop_addr", 1, number)
    _prove(
        vm,
        addr == z3.If(number == 22, word(234), z3.If(number == 5, word(238), word(0))),
    )

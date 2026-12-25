"""Symbolic checks against an inventory with two aliases of a property table."""

import pytest
import z3
from tools.symbolic import calculate
from tools.symbolic_memory import Memory
from tools.world import inventory


def bv(value):
    """Use VM operands."""
    return z3.BitVecVal(value, 16)


@pytest.fixture(name="model")
def memory():
    """Two objects share a table with one-byte and three-byte properties."""
    story = bytearray(640)
    story[0] = 3
    story[10:16] = bytes.fromhex("0220 0040 0280")
    story[614] = story[623] = 112
    story[613] = story[622] = 2
    story[624:632] = bytes.fromhex("00 45 123456 01 78 00")
    return Memory(inventory(story))


MEM = z3.Array("mem", z3.BitVecSort(16), z3.BitVecSort(8))


def prove(*properties):
    """Refute any violation, including invalid operands."""
    solver = z3.Solver()
    solver.add(z3.Not(z3.And(*properties)))
    assert solver.check() == z3.unsat


def test_table(model):
    """Alias a global with wrapping table indices and overlapping byte writes."""
    val = z3.BitVec("val", 16)
    mem, _ = model.store(MEM, {"store_global": 0}, [val])
    high, _ = model.load(mem, "byte_at", [bv(65535), bv(65)])
    prove(high == z3.LShR(val, 8), model.read(mem, "global:0") == val)
    mem, _ = model.store(mem, "store_byte", [bv(64), bv(1), bv(0x1AA)])
    word, checks = model.load(mem, "word_at", [bv(66), bv(-1)])
    prove(*checks, word == (val & 0xFF00) | 0xAA)
    mem, checks = model.store(mem, "store_word", [bv(65), bv(0), bv(0x9876)])
    prove(*checks, mem[65] == 0x98, mem[66] == 0x76)
    _, checks = model.load(mem, "word_at", [bv(1), bv(-1)])
    prove(z3.Not(z3.And(*checks)))


def test_links(model):
    """A symbolic receiver updates only the receiver's parent."""
    obj = z3.BitVec("obj", 16)
    mem, valid = model.store(MEM, "move", [obj, bv(2)])
    inside, checks = model.load(mem, "inside", [obj, bv(2)])
    prove(
        z3.And(*valid) == z3.Or(obj == 1, obj == 2),
        z3.Implies(z3.And(*valid), z3.And(*checks, inside == 1)),
        z3.Implies(
            obj == 1, model.read(mem, "parent:2") == model.read(MEM, "parent:2")
        ),
    )
    mem, checks = model.store(mem, "remove", [bv(1)])
    parent, _ = model.load(mem, "parent", [bv(1)])
    prove(*checks, parent == 0, model.load(mem, "parent", [bv(0)])[0] == 0)


def test_flags(model):
    """Bit zero is the high bit and flags share bytes with raw memory."""
    bit = z3.BitVec("bit", 16)
    mem, valid = model.store(MEM, "set_attribute", [bv(1), bit])
    flag, checks = model.load(mem, "attribute", [bv(1), bit])
    prove(
        z3.And(*valid) == z3.ULT(bit, 32),
        z3.Implies(z3.And(*valid), z3.And(*checks, flag == 1)),
        z3.Implies(bit == 0, mem[606] == MEM[606] | 128),
    )
    mem, checks = model.store(MEM, "clear_attribute", [bv(1), bv(31)])
    prove(*checks, mem[609] == MEM[609] & 254, model.read(mem, "attribute:1:31") == 0)


def test_properties(model):
    """Use explicit addresses, implicit defaults and symbolic property selectors."""
    obj, num = z3.BitVecs("obj num", 16)
    address, valid = model.load(MEM, "property_address", [obj, num])
    mem, writable = model.store(MEM, "store_property", [obj, num, bv(0x9876)])
    alias = model.read(mem, "property:2:5")
    prove(
        z3.And(*writable)
        == z3.And(z3.Or(obj == 1, obj == 2), z3.Or(num == 1, num == 5)),
        z3.Implies(
            z3.And(*valid, num == 5),
            z3.And(address == 626, alias == 0x9876, mem[628] == MEM[628]),
        ),
        z3.Implies(
            z3.And(*valid, num == 1), z3.And(mem[630] == 0x76, mem[631] == MEM[631])
        ),
    )
    value, checks = model.load(MEM, "property", [bv(1), bv(2)])
    prove(*checks, value == model.read(MEM, "default:2"))
    length, checks = model.load(MEM, "property_length", [address])
    prove(
        z3.Implies(z3.And(*valid, num == 5), z3.And(*checks, length == 3)),
        model.load(MEM, "property_length", [bv(630)])[0] == 1,
        model.load(MEM, "property_length", [bv(0)])[0] == 0,
    )
    with pytest.raises(NotImplementedError):
        model.load(MEM, "property_length", [bv(627)])


def test_unsupported(model):
    """Parent-only assignments cannot support navigation of linked lists."""
    with pytest.raises(NotImplementedError):
        model.read(MEM, "child:1")
    with pytest.raises(NotImplementedError):
        model.load(MEM, "sibling", [bv(1)])
    with pytest.raises(NotImplementedError):
        model.store(MEM, "call", [])


def test_computed_variable(model):
    """Variable numbers select a local or global and never the stack."""
    number, local, val = z3.BitVecs("number local val", 16)
    mem, stored = model.store(MEM, "store_variable", [number, val])
    value, checks = model.load(mem, "variable", [number, local])
    chosen, _ = calculate(model, mem, "choose", [number, bv(1), val, local])
    prove(
        z3.Implies(number == 17, model.read(mem, "global:1") == val),
        z3.Implies(z3.And(number >= 16, number < 256), value == val),
        z3.Implies(number == 1, z3.And(mem == MEM, value == local, chosen == val)),
        z3.Implies(number == 2, z3.And(z3.Not(z3.And(*checks)), chosen == local)),
        z3.Implies(number == 0, z3.Not(z3.And(*stored))),
    )

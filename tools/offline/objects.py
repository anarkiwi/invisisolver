"""V3 object opcodes over a symbolic byte array (Z-machine standard, section 12)."""

import z3

_PARENT, _SIBLING, _CHILD = 4, 5, 6
_LINKS = {"get_parent": _PARENT, "get_sibling": _SIBLING, "get_child": _CHILD}
OPS = frozenset(_LINKS) | {
    "jin",
    "remove_obj",
    "insert_obj",
    "test_attr",
    "set_attr",
    "clear_attr",
    "get_prop",
    "get_prop_addr",
    "put_prop",
    "get_next_prop",
    "get_prop_len",
}


def _field(vm, item, offset):
    return vm.ir["initial_memory"]["objects"] + 62 + 9 * (item - 1) + offset


def _relative(vm, item, offset):
    return z3.If(item == 0, 0, vm.byte(_field(vm, item, offset)))


def _write(vm, enabled, address, value):
    address = z3.If(enabled, address, 0)
    vm.set_byte(address, z3.If(enabled, value, vm.byte(address)))


def _move(vm, item, destination=None):
    """In a well-formed tree a non-head member has one predecessor with the same parent."""
    enabled = item != 0 if destination is None else z3.And(item != 0, destination != 0)
    item = z3.If(enabled, item, 0)
    parent = _relative(vm, item, _PARENT)
    attached = z3.And(enabled, parent != 0)
    head = _field(vm, parent, _CHILD)
    first = vm.byte(head) == item
    interior = z3.And(attached, z3.Not(first))
    prev = z3.If(interior, vm.fresh("predecessor"), 0)
    link = _field(vm, prev, _SIBLING)
    vm.require(
        z3.Implies(
            interior,
            z3.And(
                prev != 0,
                z3.ULE(prev, len(vm.ir["objects"])),
                vm.byte(_field(vm, prev, _PARENT)) == parent,
                vm.byte(link) == item,
            ),
        )
    )
    _write(vm, attached, z3.If(first, head, link), _relative(vm, item, _SIBLING))
    if destination is None:
        _write(vm, attached, _field(vm, item, _PARENT), 0)
        _write(vm, attached, _field(vm, item, _SIBLING), 0)
    else:
        child = _field(vm, z3.If(enabled, destination, 0), _CHILD)
        _write(vm, enabled, _field(vm, item, _SIBLING), vm.byte(child))
        _write(vm, enabled, _field(vm, item, _PARENT), destination)
        _write(vm, enabled, child, item)


def _attribute(vm, op, item, bit):
    valid = z3.And(item != 0, z3.ULT(bit, 32))
    at = z3.If(valid, _field(vm, item, z3.LShR(bit, 3)), 0)
    mask = z3.LShR(z3.BitVecVal(128, 16), bit & 7)
    old = vm.byte(at)
    if op == "test_attr":
        return z3.And(valid, old & mask != 0)
    _write(vm, valid, at, old | mask if op == "set_attr" else old & ~mask)
    return None


def _header(vm, item, target):
    """Follow the live, descending list of nonzero five-bit property numbers."""
    table = z3.If(item == 0, 0, vm.word(_field(vm, item, 7)))
    first = table + 1 + 2 * vm.byte(table)
    vm.require(z3.UGT(first, table))
    cursor = z3.If(item == 0, 0, first)
    target = z3.simplify(target)
    lower_bound = target.as_long() if z3.is_bv_value(target) else 0
    for _ in range(31 - lower_bound):
        header = vm.byte(cursor)
        advance = z3.And(item != 0, z3.UGT(header & 31, target))
        end = cursor + 2 + z3.LShR(header, 5)
        vm.require(z3.Implies(advance, z3.UGT(end, cursor)))
        cursor = z3.If(advance, end, cursor)
    header = z3.If(item == 0, 0, vm.byte(cursor))
    vm.require(z3.ULE(header & 31, target))
    return cursor + 1, header


def _get(vm, item, number, address, single):
    default = vm.ir["initial_memory"]["objects"] - 2
    vm.require(
        z3.Implies(
            z3.And(item != 0, address == 0), z3.ULE(number, (65535 - default) // 2)
        )
    )
    at = z3.If(item == 0, 0, z3.If(address == 0, default + 2 * number, address))
    byte = z3.And(address != 0, single)
    value = z3.If(byte, vm.byte(at), vm.word(z3.If(byte, 0, at)))
    return z3.If(item == 0, 0, value)


def _property(vm, op, item, number, value=None):
    first = z3.And(number == 0, op == "get_next_prop")
    data, header = _header(vm, item, z3.If(first, 31, number))
    found = header & 31
    present = z3.And(found != 0, found == number)
    address = z3.If(present, data, 0)
    single = z3.ULT(header, 32)
    if op == "get_prop_addr":
        return address
    if op == "get_prop":
        return _get(vm, item, number, address, single)
    vm.require(z3.Or(present, first, item == 0))
    if op == "get_next_prop":
        following = data + 1 + z3.LShR(header, 5)
        vm.require(z3.Implies(present, z3.UGT(following, data)))
        next_id = vm.byte(z3.If(present, following, 0)) & 31
        return z3.If(present, next_id, found)
    _write(vm, present, data, z3.If(single, value, z3.LShR(value, 8)))
    _write(vm, z3.And(present, z3.Not(single)), data + 1, value)
    return None


def lower(vm, op, args):
    """Return the stored word and branch predicate, using None for absent outputs."""
    if op in _LINKS:
        result = _relative(vm, args[0], _LINKS[op])
        return result, None if op == "get_parent" else result != 0
    if op == "jin":
        return None, _relative(vm, args[0], _PARENT) == args[1]
    if op in ("test_attr", "set_attr", "clear_attr"):
        return None, _attribute(vm, op, *args)
    if op in ("insert_obj", "remove_obj"):
        _move(vm, *args)
        return None, None
    if op == "get_prop_len":
        at = args[0]
        size = z3.LShR(vm.byte(z3.If(at == 0, 0, at - 1)), 5) + 1
        return z3.If(at == 0, 0, size), None
    if op not in OPS:
        raise ValueError(f"unknown object instruction {op}")
    return _property(vm, op, *args), None

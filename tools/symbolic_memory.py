"""V3 byte-array semantics with fixed inventory layout and parent-only links.

Raw table accesses assume a valid mapped address and must preserve the object
directory and property headers. Moves do not maintain child or sibling lists.
"""

import z3


def _bv(value):
    return z3.BitVecVal(value, 16)


def _predicate(test):
    return z3.If(test, _bv(1), _bv(0))


def _byte(mem, address):
    return z3.ZeroExt(8, mem[address])


def _word(mem, address):
    return z3.Concat(mem[address], mem[address + 1])


def _write(mem, address, value):
    high = z3.Store(mem, address, z3.Extract(15, 8, value))
    return z3.Store(high, address + 1, z3.Extract(7, 0, value))


def _range(value, maximum):
    return z3.ULE(value - 1, maximum - 1)


class Memory:
    """Address inventory fields in a Z3 Array(BitVec(16), BitVec(8))."""

    def __init__(self, fields):
        self.fields = fields
        self.count = sum(k.startswith("parent:") for k in fields)
        self.base = fields["parent:1"]["address"]
        self.props = {}
        self.lengths = {}
        self.length_table = None
        self.tables = {}
        for key, field in fields.items():
            if key.startswith("property:"):
                obj, num = map(int, key.split(":")[1:])
                self.lengths[field["address"]] = field["width"]
                self.props[obj, num] = field["address"] | ((field["width"] == 1) << 16)

    def read(self, mem, key):
        """Read a concrete field, taking the first word of long properties."""
        if key.startswith(("child:", "sibling:")):
            raise NotImplementedError(key)
        field = self.fields[key]
        address = field["address"]
        if "mask" in field:
            return _predicate(mem[address] & field["mask"] != 0)
        return _byte(mem, address) if field["width"] == 1 else _word(mem, address)

    def _property(self, obj, num):
        # Pack the address and byte-width flag in a sparse lookup array.
        pair = tuple(x.as_long() if z3.is_bv_value(x) else None for x in (obj, num))
        if None not in pair:
            data = z3.BitVecVal(self.props.get(pair, 0), 17)
        else:
            if pair not in self.tables:
                table = z3.K(z3.BitVecSort(16), z3.BitVecVal(0, 17))
                for (receiver, number), value in self.props.items():
                    if pair[0] in (None, receiver) and pair[1] in (None, number):
                        table = z3.Store(table, receiver * 32 + number, value)
                self.tables[pair] = table
            data = self.tables[pair][obj * 32 + num]
        return (
            z3.Extract(15, 0, data),
            z3.Extract(16, 16, data) == 1,
            [_range(obj, self.count), _range(num, 31)],
        )

    def _length(self, address):
        """Use the fixed property layout for addresses returned by get_prop_addr."""
        if z3.is_bv_value(address):
            pos = address.as_long()
            if pos and pos not in self.lengths:
                raise NotImplementedError(f"unknown property address {pos}")
            return _bv(self.lengths.get(pos, 0)), []
        if self.length_table is None:
            table = z3.K(z3.BitVecSort(16), _bv(0))
            for pos, width in self.lengths.items():
                table = z3.Store(table, pos, _bv(width))
            self.length_table = table
        length = self.length_table[address]
        return length, [z3.Or(address == 0, length != 0)]

    def _variable(self, number, count=15):
        """Locate a global, excluding the stack and locals beyond the frame."""
        address = self.fields["global:0"]["address"] + 2 * (number - 16)
        checks = [number != 0, z3.Or(z3.UGE(number, 16), z3.ULE(number, count))]
        return address, checks

    def _load_variable(self, mem, number, *local):
        """Select a local or global by its number."""
        number = number & 255
        address, checks = self._variable(number, len(local))
        value = _word(mem, address)
        for i, item in enumerate(local, 1):
            value = z3.If(number == i, item, value)
        return value, checks

    def _store_variable(self, mem, number, value):
        """Update a global. The routine's locals follow separate definitions."""
        number = number & 255
        address, checks = self._variable(number)
        return z3.If(z3.UGE(number, 16), _write(mem, address, value), mem), checks

    def _flag(self, obj, bit):
        address = self.base + (obj - 1) * 9 - 4 + z3.LShR(bit, 3)
        mask = z3.LShR(z3.BitVecVal(128, 8), z3.Extract(7, 0, bit) & 7)
        return address, mask, [_range(obj, self.count), z3.ULT(bit, 32)]

    def load(self, mem, op, args):
        """Return a BV16 result and the necessary operand constraints."""
        if op in ("byte_at", "word_at"):
            read, width = (_byte, 1) if op == "byte_at" else (_word, 2)
            address = args[0] + width * args[1]
            return read(mem, address), [address != 65535] if width == 2 else []
        if op in ("parent", "inside"):
            obj = args[0]
            parent = z3.If(obj == 0, _bv(0), _byte(mem, self.base + (obj - 1) * 9))
            value = parent if op == "parent" else _predicate(parent == args[1])
            return value, [z3.ULE(obj, self.count)]
        if op == "attribute":
            address, mask, checks = self._flag(*args)
            return _predicate(mem[address] & mask != 0), checks
        if op in ("property_length", "variable"):
            return (
                self._length(args[0])
                if op == "property_length"
                else self._load_variable(mem, *args)
            )
        if op in ("property", "property_address"):
            address, short, checks = self._property(*args)
            if op == "property_address":
                return address, checks
            default = self.fields["default:1"]["address"] + 2 * (args[1] - 1)
            location = z3.If(address == 0, default, address)
            return z3.If(short, _byte(mem, location), _word(mem, location)), checks
        raise NotImplementedError(op)

    def store(self, mem, op, args):
        """Return the updated byte array and necessary operand constraints."""
        if isinstance(op, dict) and "store_global" in op:
            field = self.fields[f"global:{op['store_global']}"]
            return _write(mem, field["address"], args[0]), []
        if op == "store_byte":
            return z3.Store(mem, args[0] + args[1], z3.Extract(7, 0, args[2])), []
        if op in ("store_word", "store_variable"):
            if op == "store_word":
                address = args[0] + 2 * args[1]
                checks = [address != 65535]
                mem = _write(mem, address, args[2])
            else:
                mem, checks = self._store_variable(mem, *args)
            return mem, checks
        if op in ("move", "remove"):
            address = self.base + (args[0] - 1) * 9
            checks = [_range(args[0], self.count)]
            value = _bv(0)
            if op == "move":
                value = args[1]
                checks.append(_range(value, self.count))
            return z3.Store(mem, address, z3.Extract(7, 0, value)), checks
        if op in ("set_attribute", "clear_attribute"):
            address, mask, checks = self._flag(*args)
            byte = mem[address]
            return (
                z3.Store(
                    mem, address, byte | mask if op == "set_attribute" else byte & ~mask
                ),
                checks,
            )
        if op == "store_property":
            address, short, checks = self._property(*args[:2])
            byte = z3.Store(mem, address, z3.Extract(7, 0, args[2]))
            return z3.If(short, byte, _write(mem, address, args[2])), [
                *checks,
                address != 0,
            ]
        raise NotImplementedError(op)

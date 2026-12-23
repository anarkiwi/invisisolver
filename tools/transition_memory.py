"""Concrete V3 field and table operations for a single lifted transition."""


class Memory:
    """Copy prompt bytes while sharing the fixed object and property layout."""

    def __init__(self, data, fields):
        self.data = bytearray(data)
        self.fields = fields
        self.changed = set()
        self.limit = self._read(14, 2)

    def _read(self, address, width=1):
        end = address + width
        if address < 0 or end > min(65536, len(self.data)):
            raise NotImplementedError(f"read {address}:{width}")
        return int.from_bytes(self.data[address:end], "big")

    def _write(self, address, width, value):
        end = address + width
        if address < 0 or end > self.limit:
            raise NotImplementedError(f"write {address}:{width}")
        self.data[address:end] = (value & ((1 << (8 * width)) - 1)).to_bytes(
            width, "big"
        )

    def _field(self, key):
        if key not in self.fields:
            raise NotImplementedError(key)
        return self.fields[key]

    def read(self, key):
        """Read the complete inventory value, including long properties."""
        field = self._field(key)
        value = self._read(field["address"], field["width"])
        return int(bool(value & field["mask"])) if "mask" in field else value

    def write(self, key, value):
        """Assign a complete field, preserving neighboring attribute bits."""
        field = self._field(key)
        if "mask" in field:
            old = self._read(field["address"])
            mask = field["mask"]
            value = old | mask if value else old & ~mask
        self._write(field["address"], field["width"], value)
        self.changed.add(key)

    def _move(self, obj, dest):
        parent = self.read(f"parent:{obj}")
        if dest:
            first = self.read(f"child:{dest}")
            if first == obj:
                return
        if parent:
            link = f"child:{parent}"
            seen = set()
            while (child := self.read(link)) != obj:
                if not child or child in seen:
                    raise NotImplementedError(f"broken sibling chain for {obj}")
                seen.add(child)
                link = f"sibling:{child}"
            self.write(link, self.read(f"sibling:{obj}"))
        if parent or dest:
            self.write(f"parent:{obj}", dest)
            self.write(f"sibling:{obj}", first if dest else 0)
            if dest:
                self.write(f"child:{dest}", obj)

    def _property(self, op, obj, number):
        parent = self._field(f"parent:{obj}")
        key = f"property:{obj}:{number}"
        prop = self.fields.get(key)
        if op == "next_property":
            if not number:
                table = self._read(parent["address"] + 3, 2)
                header = table + 1 + 2 * self._read(table)
            else:
                field = self._field(key)
                header = field["address"] + field["width"]
            return self._read(header) & 31
        if not 1 <= number <= 31:
            raise NotImplementedError(key)
        if op == "property_address":
            return prop["address"] if prop else 0
        if not prop:
            return self.read(f"default:{number}")
        return self._read(prop["address"], min(prop["width"], 2))

    def load(self, op, args):
        """Evaluate an IR load using 16-bit table address arithmetic."""
        if op in ("word_at", "byte_at"):
            width = 2 if op == "word_at" else 1
            return self._read((args[0] + width * args[1]) & 65535, width)
        if op in ("child", "sibling", "parent"):
            return self.read(f"{op}:{args[0]}") if args[0] else 0
        if op == "inside":
            return int(self.load("parent", args) == args[1])
        if op in ("attribute", "indexed_global"):
            key = (
                f"global:{args[0]-16}"
                if op == "indexed_global"
                else f"attribute:{args[0]}:{args[1]}"
            )
            return self.read(key)
        if op == "property_length":
            return 1 + (self._read(args[0] - 1) >> 5) if args[0] else 0
        if op in ("property", "property_address", "next_property"):
            return self._property(op, *args)
        raise NotImplementedError(op)

    def store(self, op, args):
        """Execute one effect, including the object list updates of a move."""
        if isinstance(op, dict) and "store_global" in op:
            self.write(f"global:{op['store_global']}", args[0])
        elif op == "store_indexed_global":
            self.write(f"global:{args[0]-16}", args[1])
        elif op in ("store_byte", "store_word"):
            width = 2 if op == "store_word" else 1
            self._write((args[0] + width * args[1]) & 65535, width, args[2])
        elif op in ("set_attribute", "clear_attribute"):
            self.write(f"attribute:{args[0]}:{args[1]}", op == "set_attribute")
        elif op == "store_property":
            key = f"property:{args[0]}:{args[1]}"
            field = self._field(key)
            self._write(field["address"], min(field["width"], 2), args[2])
            self.changed.add(key)
        elif op == "remove":
            self._move(args[0], 0)
        elif op == "move" and args[1]:
            self._move(*args)
        else:
            raise NotImplementedError(op)


RNG = 1 << 16


class PathMemory(Memory):
    """Track entry reads and final assignments in the same physical namespace."""

    def __init__(self, data, fields):
        self.inputs = {}
        self.stores = set()
        super().__init__(data, fields)

    def _read(self, address, width=1):
        value = super()._read(address, width)
        for at in range(address, address + width):
            if at not in self.stores:
                self.inputs.setdefault(at, self.data[at])
        return value

    def _write(self, address, width, value):
        super()._write(address, width, value)
        self.stores.update(range(address, address + width))

    def assignments(self, stream):
        """Keep blind stores even when the representative already held that value."""
        result = {at: self.data[at] for at in sorted(self.stores)}
        if stream:
            before, after = stream
            self.inputs.update(enumerate(before, RNG))
            result.update(enumerate(after, RNG))
        return result


def aliases(fields):
    """Resolve overlapping field names for each physical write."""
    result = {}
    for key, field in fields.items():
        start = field["address"]
        for address in range(start, start + field["width"]):
            result.setdefault(address, []).append(key)
    return result


def values(memory, index, writes):
    """Read named fields from the post-state, including raw table aliases."""
    keys = {key for address in writes for key in index.get(address, ())}
    return {key: memory.read(key) for key in sorted(keys)}


def entry(data, rng, keys):
    """Select physical inputs, with the random stream after the V3 address space."""
    return {k: data[k] if k < RNG else rng[k - RNG] for k in keys}

"""Map V3 story fields to byte ranges and initial values."""


def _read(data, address, width=1):
    if address + width > len(data):
        raise ValueError(f"field at {address} extends beyond dynamic memory")
    return int.from_bytes(data[address : address + width], "big")


def _entries(data, start):
    """Infer the directory extent from the earliest property table."""
    limit = len(data)
    entries = []
    while start < limit:
        table = _read(data, start + 7, 2)
        entries.append((start, table))
        start += 9
        limit = min(limit, table)
        if start > limit or len(entries) > 255:
            raise ValueError("invalid V3 object directory")
    if not entries:
        raise ValueError("missing V3 object directory")
    return entries


def _properties(data, table):
    pos = table + 1 + 2 * _read(data, table)
    while header := _read(data, pos):
        number = header & 31
        if not number:
            raise ValueError("invalid V3 property number")
        width = 1 + (header >> 5)
        yield number, pos + 1, width
        pos += 1 + width


def _add_objects(data, objects, add):
    entries = _entries(data, objects + 62)
    for obj, (base, table) in enumerate(entries, 1):
        for offset, link in enumerate(("parent", "sibling", "child"), 4):
            if data[base + offset] > len(entries):
                raise ValueError(f"invalid {link} of object {obj}")
            add(f"{link}:{obj}", base + offset)
        for bit in range(32):
            add(f"attribute:{obj}:{bit}", base + bit // 8, mask=128 >> (bit % 8))
        for number, address, width in _properties(data, table):
            add(f"property:{obj}:{number}", address, width)


def inventory(story: bytes) -> dict[str, dict]:
    """Index V3 globals, default properties, object links, flags and properties."""
    if len(story) < 64 or story[0] != 3:
        raise ValueError("expected a V3 story")
    bound = _read(story, 14, 2)
    objects = _read(story, 10, 2)
    variables = _read(story, 12, 2)
    if bound > len(story) or min(objects, variables) < 64:
        raise ValueError("invalid V3 memory layout")
    data = memoryview(story)[:bound]
    fields = {}

    def add(key, address, width=1, mask=None):
        initial = _read(data, address, width)
        field = {"address": address, "width": width, "initial": initial}
        if mask is not None:
            field.update(mask=mask, initial=int(bool(initial & mask)))
        # Some stories repeat a property number. Lookup returns the first.
        fields.setdefault(key, field)

    for slot in range(240):
        add(f"global:{slot}", variables + 2 * slot, 2)
    for number in range(1, 32):
        add(f"default:{number}", objects + 2 * (number - 1), 2)
    _add_objects(data, objects, add)
    return fields

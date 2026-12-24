"""Expand V3 IR roots using object dispatch and callback registration sites."""

from collections import defaultdict, deque
import hashlib
import json
import subprocess


def propagate(seeds, edges):
    """Least fixed point of copy edges, including recursive forwarding."""
    values = defaultdict(set)
    pending = deque(seeds)
    while pending:
        node, value = pending.popleft()
        if value not in values[node]:
            values[node].add(value)
            pending.extend((dest, value) for dest in edges.get(node, ()))
    return values


def arguments(functions):
    """Collect literal actual parameters forwarded through direct calls."""
    seeds = []
    edges = defaultdict(set)
    for root, fn in functions.items():
        for effect in fn["effects"]:
            args = effect["args"]
            if effect["op"] != "call" or "word" not in args[0]:
                continue
            for i, arg in enumerate(args[1:]):
                dest = (str(2 * args[0]["word"]), i)
                if "word" in arg:
                    seeds.append((dest, arg["word"]))
                if "input" in arg:
                    edges[root, arg["input"]].add(dest)
    return propagate(seeds, edges)


def bases(fn, atom):
    """Track table bases through pointer increments and loop joins."""
    todo = [atom]
    seen = set()
    while todo:
        value = todo.pop()
        if "global" in value:
            yield value["global"]["slot"]
        elif "ref" in value and value["ref"] not in seen:
            seen.add(value["ref"])
            expr = fn["defs"][str(value["ref"])]
            if expr["op"] in ("add", "sub"):
                todo.append(expr["args"][0])
            elif "phi" in expr["op"]:
                todo.extend(expr["args"])


def table_keys(fn, args):
    """Pair the buffer pointer's global with its constant word offset."""
    if "word" in args[1]:
        for slot in bases(fn, args[0]):
            yield slot, args[1]["word"]


def registrations(functions):
    """Index callback candidates by the table column receiving them."""
    inputs = arguments(functions)
    registered = defaultdict(set)
    for root, fn in functions.items():
        for effect in fn["effects"]:
            if effect["op"] == "store_word":
                args = effect["args"]
                value = args[2]
                for key in table_keys(fn, args):
                    if "word" in value:
                        registered[key].add(value["word"])
                    if "input" in value:
                        registered[key].update(inputs[root, value["input"]])
    return registered


def candidates(ir, fields):
    """Find packed addresses consumed by indirect call operands."""
    properties = defaultdict(list)
    for key, field in fields.items():
        if key.startswith("property:") and field["width"] == 2:
            properties[int(key.split(":")[2])].append((key, field["initial"]))
        if (
            key.startswith("property:")
            and field["width"] == 3
            and field["initial"] & 255 == 0
            and key.split(":")[2] in ir["grammar"]["directions"]
        ):
            yield key, field["initial"] >> 8
    tables = registrations(ir["functions"])
    for fn in ir["functions"].values():
        for effect in fn["effects"]:
            if effect["op"] != "call" or "ref" not in effect["args"][0]:
                continue
            expr = fn["defs"][str(effect["args"][0]["ref"])]
            args = expr["args"]
            if expr["op"] == "property":
                yield from properties[args[1].get("word")]
            if expr["op"] == "word_at":
                for slot, index in table_keys(fn, args):
                    for packed in tables[slot, index]:
                        yield f"callback:{slot}:{index}", packed


def paired_handlers(fn, called):
    """Recognize handler_property := room_table[2 * index + 1]."""

    def expr(atom):
        return fn["defs"].get(str(atom.get("ref")), {})

    for effect in fn["effects"]:
        if effect["op"] != "store_property":
            continue
        _, prop, value = effect["args"]
        load = expr(value)
        if prop.get("word") not in called or load.get("op") != "word_at":
            continue
        base, index = map(expr, load["args"])
        if base.get("op") != "property_address" or index.get("op") != "add":
            continue
        stride, offset = index["args"]
        mul = expr(stride)
        if (
            offset == {"word": 1}
            and mul.get("op") == "mul"
            and mul["args"][1] == {"word": 2}
        ):
            yield base["args"][1].get("word")


def table_handlers(ir, fields):
    """Find packed routine columns copied into indirectly called properties."""
    functions = ir["functions"].values()
    called = set()
    for fn in functions:
        for effect in fn["effects"]:
            if effect["op"] == "call":
                expr = fn["defs"].get(str(effect["args"][0].get("ref")), {})
                if expr.get("op") == "property" and "word" in expr["args"][1]:
                    called.add(expr["args"][1]["word"])
    tables = {n for fn in functions for n in paired_handlers(fn, called)}
    for key, field in fields.items():
        if (
            key.startswith("property:")
            and int(key.split(":")[2]) in tables
            and field["width"] % 4 == 0
        ):
            for shift in range(0, field["width"] * 8, 32):
                yield key, (field["initial"] >> shift) & 65535


def _bindings(ir, fields, paired):
    yield from candidates(ir, fields)
    if paired:
        yield from table_handlers(ir, fields)


def expand(
    solver, path, story, fields, options, *, paired=False
):  # pylint: disable=too-many-arguments
    """Relift the closure of discovered roots, retaining binding evidence."""
    roots = defaultdict(set)
    entry = int.from_bytes(story[6:8], "big") - 1
    if entry >= 64 and story[entry] == 0:
        roots[entry].add("entry")
    digest = hashlib.sha256(story).hexdigest()
    while True:
        args = [
            solver,
            path,
            "--ir",
            *options,
            *(f"--routine={pc:x}" for pc in sorted(roots)),
        ]
        ir = json.loads(subprocess.check_output(args))
        if ir["story_sha256"] != digest:
            raise ValueError("IR story mismatch")
        ir.setdefault("grammar", {"directions": {}, "forms": []})
        found = set()
        for label, packed in _bindings(ir, fields, paired):
            pc = packed * 2
            if (
                64 <= pc < len(story)
                and story[pc] <= 15
                and pc + 1 + 2 * story[pc] < len(story)
            ):
                if (
                    pc not in roots
                    and str(pc) not in ir["functions"]
                    and str(pc) not in ir["opaque"]
                ):
                    found.add(pc)
                roots[pc].add(label)
        if not found:
            return ir, {pc: sorted(labels) for pc, labels in roots.items()}


def paths(source, roots):
    """Lift specific routines and their direct helpers with indexed globals."""
    solver, story, digest = source
    result = subprocess.run(
        [
            solver,
            story,
            "--ir",
            "--paths",
            *(f"--routine={root:x}" for root in sorted(roots)),
        ],
        capture_output=True,
        check=True,
    )
    ir = json.loads(result.stdout)
    if ir["story_sha256"] != digest:
        raise ValueError("indirect target story mismatch")
    return ir

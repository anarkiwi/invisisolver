"""Measure whether every pinned story has the shapes that one compiler and one library leave.

Four are measured: exits of rooms as typed data, object routines as chains of tests of the verb,
a table of syntaxes from the verbs of the dictionary to routines, and reducible control flow.
The dictionary, the object tree and the dispatcher in the p-code of dezorkify name the tables.
"""

import argparse
from collections import Counter, defaultdict, namedtuple
import json
from pathlib import Path
import re
import subprocess
import tomllib

import dezorkify as dz
import networkx as nx
import numpy as np
from tqdm import tqdm

from tools.survey import CATALOG, PIPELINE, story, table

GLOBALS = re.compile(r"z\.globals = \[[^\]]*\](?:, )?")
BYTES = re.compile(r'dense<"[^"]*">')
FUNC = re.compile(r"\s*func\.func (@[\w$.-]+)\(([^)]*)\)(?:.*z\.address = (\d+))?")
BLOCK = re.compile(r"\s*(\^\w+)(?:\(([^)]*)\))?:")
LINE = re.compile(r"\s*(?:(%[\w$.#:-]+) = )?([a-z_]+(?:\.[a-z_]+)*) ?(.*)")
VALUE = re.compile(r"%[\w$.-]+")
LABEL = re.compile(r"\^\w+")
ROW = re.compile(r"\s*(\d+)\.\s+([0-9a-f]+)\s+([0-9a-f]+)\s")
SIZES = {"fixed": lambda first: 8, "compact": lambda first: (2, 4, 7, 0)[first >> 6]}
IMAGE = "dezorkify-mlir-check"
TESTS = "verb attribute parent flag global argument call other".split()

Story = namedtuple("Story", "version memory info code routines strings")
Op = namedtuple("Op", "name operands rest")
Func = namedtuple("Func", "name address defs arguments tests edges")


def word(memory, at):
    """The big-endian word at an address."""
    return int(memory[at]) << 8 | int(memory[at + 1])


def unpacked(memory, value, offset):
    """The address of a packed one, with the header offset of its kind in versions 6 and 7."""
    scale = {3: 2, 8: 8}.get(int(memory[0]), 4)
    shift = 8 * word(memory, offset) if memory[0] in (6, 7) else 0
    return scale * value + shift


def packed(memory, addresses, offset):
    """The words that are the packed addresses of some places."""
    values = range(1, 65536)
    return {v for v in values if unpacked(memory, v, offset) in addresses}


def texts(memory, spans):
    """Where strings can start, with the kind of span that an audit takes the bytes for.

    A string starts at the first place for a packed address after a word that ends one.
    """
    starts = {}
    step = unpacked(memory, 1, 0x2A) - unpacked(memory, 0, 0x2A)
    for span in spans:
        if span["kind"] in ("text", "unexplained", "routine"):
            first = span["address"] + span["address"] % 2
            end = span["address"] + span["length"]
            words = np.arange(first, end - 1, 2)
            found = -(-np.r_[first, words[memory[words] >= 128] + 2] // step) * step
            starts |= dict.fromkeys(found[found < end].tolist(), span["kind"])
    return starts


def opened(path):
    """A story with its decoded tables, routines and strings."""
    program = dz.Program.open(path)
    memory = np.fromfile(path, np.uint8)
    info, code = program.info(), program.disasm()
    routines = {r["address"] for r in code["routines"]} - {None}
    strings = texts(memory, program.audit()["spans"])
    return Story(info["version"], memory, info, code, routines, strings)


def lifted(name, path, args):
    """The p-code of a story with its slots promoted, from a directory of facts or an image."""
    kept = args.facts and args.facts / f"{name}.mlir"
    if kept and kept.exists():
        return kept.read_text(encoding="utf-8")
    lift = subprocess.run(
        [args.dezorkify, "pcode", path], capture_output=True, text=True, check=True
    )
    run = ["docker", "run", "-i", "--rm", "--ulimit", "core=0", args.image, "mlir-opt"]
    run += ["--load-dialect-plugin=/dialect/z.so", "--load-pass-plugin=/dialect/z.so"]
    run += [f"--pass-pipeline={PIPELINE}"]
    done = subprocess.run(
        run, input=lift.stdout, capture_output=True, text=True, check=True
    )
    return done.stdout


def classed(data):
    """Directions and verbs of a dictionary whose words end with classes after a meaning.

    The class of directions is the one bit whose words all have a meaning with a high byte and
    no low byte: the number of a property. As in infodump, the top bit of the last byte is
    another set of classes, and a verb has the lowest bit and a pointer to its syntaxes.
    """
    first = data[:, -1] < 128
    kinds = data[:, 2:] @ (256 ** np.arange(data.shape[1] - 2)[::-1])
    fits = []
    for bit in (1 << np.arange(8 * (data.shape[1] - 2))).tolist():
        has = first & ((kinds & bit) > 0)
        if has.any() and (data[has, 0] > 0).all() and not data[has, 1].any():
            fits.append(data[has, 0])
    meant = data[:, :2] @ np.array([256, 1])
    verbs = meant[first & (data[:, -1] % 2 > 0) & (meant > 0)]
    if len(fits) == 1:
        return {"format": "classed", "directions": fits[0], "verbs": verbs}
    return None


def classic(data):
    """Directions and verbs of a dictionary whose words start with flags of parts of speech.

    A word has a value for each of at most two parts, and the low bits of the flags name the
    part whose value comes first. Verbs count down from 255, or this is not the format.
    """
    flags, values = data[:, 0], np.c_[data[:, 1:3], np.zeros((len(data), 1), int)]
    found = []
    for bit, part in ((16, 3), (64, 1)):
        has = (flags & bit) > 0
        found.append(np.where(flags & 3 == part, values[:, 0], values[:, 1])[has])
    if found[1].max(initial=0) == 255:
        return {"format": "classic", "directions": found[0], "verbs": found[1]}
    return None


def vocabulary(words):
    """The format of the dictionary, the properties of its directions and its verbs."""
    data = np.array([w["data"] for w in words] or [[0]], int)[: len(words)]
    found = classed(data) if data.shape[1] > 2 else None
    found = found or (classic(data) if data.shape[1] > 1 else None)
    return found or {"format": None, "directions": data[:0, 0], "verbs": data[:0, 0]}


def tilings(data, kinds):
    """Every way to read bytes as fields of the kinds that hold their values."""
    if not data:
        yield ()
    for name, (width, values) in kinds.items():
        if len(data) >= width and int.from_bytes(data[:width], "big") in values:
            for rest in tilings(data[width:], kinds):
                yield (name,) + rest


def cover(ways, saved):
    """Forms that between them read all data, each the one that then says the most.

    A form says of each datum that it reads as many bits as its fields leave out of all values.
    Of forms that say as much, the one of the fewest fields is taken.
    """
    left, forms = dict(ways), []
    while left:
        counts = Counter(form for found in left.values() for form in found)
        if not counts:
            forms.append((None, sorted(left)))
            break
        form = max(counts, key=lambda f: (counts[f] * saved(f), -len(f), f))
        forms.append((form, sorted(k for k, found in left.items() if form in found)))
        left = {key: found for key, found in left.items() if form not in found}
    return forms


def fields(tale, objects, rooms):
    """The kinds of field of an exit: the size of each and the values that it can hold."""
    others = set(objects) - rooms
    kinds = {
        "room": (1, rooms),
        "object": (1, others),
        "string": (2, packed(tale.memory, tale.strings, 0x2A)),
        "routine": (2, packed(tale.memory, tale.routines, 0x28)),
        "global": (1, range(16, 256)),
        "zero": (1, {0}),
    }
    wide = {"room2": (2, rooms), "object2": (2, others)}
    return kinds | (wide if tale.version > 3 else {})


def field(tale, kinds, objects, values):
    """Every kind that all values of one field fit, and how many values there are.

    Objects give the attributes that all of them share, and strings the kinds of span that an
    audit takes their bytes for.
    """
    fit = [k for k, (_, held) in kinds.items() if values <= set(held)]
    part = {"kinds": fit, "distinct": len(values)}
    if "string" in fit:
        lie = [tale.strings[unpacked(tale.memory, v, 0x2A)] for v in values]
        part["spans"] = dict(Counter(lie))
    elif values <= set(objects):
        shared = set.intersection(*(set(objects[i]["attributes"]) for i in values))
        part["shared"] = sorted(shared)
    return part


def formed(tale, data, kinds, objects):
    """The forms of exits of one size, with what is known of each field of each form."""

    def saved(form):
        values = [len(kinds[k][1]) for k in form]
        return 8 * sum(kinds[k][0] for k in form) - float(np.log2(values).sum())

    ways = {key: set(tilings(bytes_, kinds)) for key, bytes_ in data.items()}
    for form, read in cover(ways, saved):
        ends = np.cumsum([0] + [kinds[k][0] for k in form or ()]).tolist()
        yield {
            "form": form and " ".join(form),
            "count": len(read),
            "fields": [
                field(
                    tale,
                    {k: v for k, v in kinds.items() if v[0] == b - a},
                    objects,
                    {int.from_bytes(data[key][a:b], "big") for key in read},
                )
                for a, b in zip(ends, ends[1:])
            ],
            "odd": [] if form else [[*key, data[key].hex()] for key in read],
        }


def exits(tale):
    """The forms of the data of every direction property of every room.

    Rooms are the objects of the parent that most objects with such a property have.
    """
    objects = {o["id"]: o for o in tale.info["objects"]}
    found = vocabulary(tale.info["dictionary"])
    ways = set(found["directions"].tolist())
    led = [(o, p) for o in objects.values() for p in o["properties"] if p["id"] in ways]
    parents = Counter(o["parent"] for o in {o["id"]: o for o, _ in led}.values())
    row = {"dictionary": found["format"], "directions": sorted(ways)}
    if not parents:
        return row | {"rooms": 0, "exits": 0, "elsewhere": [], "forms": []}
    rooms = {
        i for i, o in objects.items() if o["parent"] == parents.most_common(1)[0][0]
    }
    kinds = fields(tale, objects, rooms)
    sized = defaultdict(dict)
    for o, p in led:
        if o["id"] in rooms:
            sized[len(p["data"])][o["id"], p["id"]] = bytes(p["data"])
    return row | {
        "rooms": len(rooms),
        "parents": dict(parents.most_common()),
        "exits": sum(map(len, sized.values())),
        "elsewhere": [
            [o["id"], o["parent"], p["id"], bytes(p["data"]).hex()]
            for o, p in led
            if o["id"] not in rooms
        ],
        "forms": [
            {"length": size} | form
            for size, data in sorted(sized.items())
            for form in formed(tale, data, kinds, objects)
        ],
    }


def parse(text):
    """The routines of p-code: what makes each value, the tests of branches, and the edges."""
    funcs, func, label, dead = [], None, None, False
    for line in BYTES.sub("", GLOBALS.sub("", text), count=1).splitlines():
        if found := FUNC.match(line):
            arguments = VALUE.findall(found[2])
            func = Func(found[1], found[3] and int(found[3]), {}, arguments, [], [])
            funcs.append(func)
            label, dead = "^bb0", False
        elif found := BLOCK.match(line):
            label, dead = found[1], False
            merged = VALUE.findall(found[2] or "")
            func.defs.update(dict.fromkeys(merged, Op("merge", [], "")))
        elif func and (found := LINE.match(line)):
            name, rest = found[2], found[3]
            dead |= "z.never" in rest
            rest = re.sub(r" ?\{[^{}]*\}", "", rest)
            op = Op(name, VALUE.findall(rest), rest)
            targets = LABEL.findall(rest) if name.startswith("cf.") else []
            func.edges.extend((label, target) for target in targets)
            if name == "cf.cond_br" and not dead and len(set(targets)) > 1:
                func.tests.append(op.operands[0])
            elif not name.startswith("cf."):
                func.defs[found[1] or f"{label}#{len(func.defs)}"] = op
    return funcs


def number(func, value):
    """The constant that a value is, or None."""
    op = func.defs.get(value)
    if op and op.name == "arith.constant":
        return int(op.rest.split(" :")[0])
    return None


def held(func, value):
    """The global that a value was read from, or None."""
    op = func.defs.get(value)
    return int(op.rest) if op and op.name == "z.get" else None


def based(func, value, initial):
    """The address of a table that a value names: a constant, or what a global starts as."""
    place = held(func, value)
    return number(func, value) if place is None else initial(place)


def applied(funcs):
    """The values that every routine calls, itself or by a routine that calls its argument."""
    takes, sites = {}, []
    for func in funcs:
        for op in func.defs.values():
            if op.name in ("z.dispatch", "call"):
                sites.append((func, op.name == "call" and op.rest.split("(")[0], op))
    while True:
        through = defaultdict(list)
        for func, callee, op in sites:
            at = takes.get(callee, len(op.operands)) if callee else 0
            through[func.name] += op.operands[at : at + 1]
        found = {
            func.name: func.arguments.index(value)
            for func in funcs
            for value in through[func.name]
            if value in func.arguments
        }
        if found == takes:
            return [(func, through[func.name]) for func in funcs]
        takes = found


def dispatcher(funcs, initial):
    """The routines that call through a table indexed by a value that they put in a global.

    That global is the verb and the tables are those of actions. The properties that such a
    routine calls through, of objects that it reads from globals, are those of object routines.
    The table of verbs is the one that code reads at 255 less a value.
    """
    found, verbs = [], Counter()
    for func, through in applied(funcs):
        ops = list(func.defs.values())
        sets = defaultdict(set)
        for op in ops:
            if op.name == "z.set":
                sets[op.operands[0]].add(int(op.rest.split(",")[0]))
        tables, properties, verb = [], Counter(), set()
        for target in map(func.defs.get, through):
            if target and target.name == "z.loadw" and target.operands[1] in sets:
                tables.append(based(func, target.operands[0], initial))
                verb |= sets[target.operands[1]]
            elif target and target.name == "z.prop":
                if held(func, target.operands[0]) is not None:
                    properties[number(func, target.operands[1])] += 1
        for op in ops:
            less = func.defs.get(op.operands[1]) if op.name == "z.loadw" else None
            if less and less.name == "arith.subi":
                if number(func, less.operands[0]) == 255:
                    verbs[based(func, op.operands[0], initial)] += 1
        tables = [base for base in dict.fromkeys(tables) if base]
        if tables:
            found.append(
                {
                    "routine": func.address,
                    "verb": sorted(verb),
                    "tables": tables,
                    "properties": dict(properties),
                }
            )
    return found, [base for base in verbs if base]


def leaves(func, value):
    """The comparisons that an or of tests is made of."""
    op = func.defs.get(value)
    if op and op.name == "arith.ori":
        return [leaf for part in op.operands for leaf in leaves(func, part)]
    return [value]


def test(func, value, verb):
    """What one comparison of a branch looks at, and its shape where that is something else.

    A search of a table for a value is a test of that value.
    """
    op = func.defs.get(value) or Op("argument", [], "")
    if op.name == "z.attr":
        return "attribute", ""
    sides = []
    for side in op.operands if op.name == "arith.cmpi" else [value]:
        made = func.defs.get(side) or Op("argument", [], "")
        if made.name == "z.scan":
            side = made.operands[0]
            made = func.defs.get(side) or made
        place = held(func, side)
        zero = number(func, side) == 0
        name = "zero" if zero else made.name.replace("arith.constant", "constant")
        name = "argument" if side in func.arguments else name
        name = ("verb" if place in verb else "global") if place is not None else name
        sides.append(name.split(".")[-1])
    kinds = set(sides)
    shape = f"{op.name.split('.')[-1]}({','.join(sorted(sides))})"
    if "verb" in kinds:
        return "verb", shape
    if "parent" in kinds:
        return "parent", shape
    if "global" in kinds:
        return ("flag" if kinds == {"global", "zero"} else "global"), shape
    for kind in ("argument", "call"):
        if kind in kinds or (kind == "call" and "dispatch" in kinds):
            return kind, shape
    return "other", shape


def tested(funcs, reached, verb):
    """How many branches of some routines test each kind, and the shapes of the other ones."""
    kinds, shapes = Counter(), Counter()
    for func in funcs:
        for value in func.tests if func.address in reached else ():
            told = {test(func, leaf, verb) for leaf in leaves(func, value)}
            kind = told.pop() if len(told) == 1 else ("other", "mixed")
            kinds[kind[0]] += 1
            shapes[kind[1]] += kind[0] == "other"
    return {kind: kinds[kind] for kind in TESTS}, dict((+shapes).most_common())


def chains(tale, funcs):
    """What the branches of the routines of objects test, by the dispatcher of the story."""
    at = tale.info["map"]["globals"] - 32
    found, verbs = dispatcher(funcs, lambda g: word(tale.memory, at + 2 * g))
    properties = {p for d in found for p in d["properties"]}
    values = {
        word(p["data"], 0)
        for o in tale.info["objects"]
        for p in o["properties"]
        if p["id"] in properties and len(p["data"]) == 2
    }
    reached = {unpacked(tale.memory, value, 0x28) for value in values - {0}}
    tests, other = tested(funcs, reached, {g for d in found for g in d["verb"]})
    return {
        "dispatchers": found,
        "verb_tables": verbs,
        "values": len(values - {0}),
        "strays": sorted(reached - tale.routines),
        "routines": len(reached & {func.address for func in funcs}),
        "tests": tests,
        "other": other,
    }


def lines(memory, at, size):
    """The actions of the syntax lines of one verb, and the address after them."""
    actions, end = [], at + 1
    for _ in range(int(memory[at])):
        wide = size(int(memory[end]))
        if not wide or end + wide > len(memory):
            return None, end
        actions.append(int(memory[end + 7 if wide == 8 else end + 1]))
        end += wide
    return actions, end


def syntaxes(tale, verbs, base):
    """The syntax lines of every verb, in the format whose lines fill the table of verbs.

    The table has a pointer for each verb number from 255 down. A format fits if the lines of
    no verb reach those of the next, and as many bytes lie between each two.
    """
    count = 256 - int(verbs.min())
    starts = [word(tale.memory, base + 2 * n) for n in range(count)]
    for name, size in SIZES.items():
        read = {at: lines(tale.memory, at, size) for at in sorted(set(starts))}
        gaps = {b - end for (_, end), b in zip(read.values(), list(read)[1:])}
        if all(a is not None for a, _ in read.values()) and len(gaps) < 2:
            if min(gaps, default=0) >= 0:
                actions = [a for at in starts for a in read[at][0]]
                return {"format": name, "gap": sorted(gaps), "actions": actions}
    return {"format": None, "actions": []}


def pointed(tale, verbs, end):
    """The syntax lines of the verbs whose words point to them, in the layout of infodump.

    A verb has an action without objects or 65535, and after a word the addresses of its lines
    with one object and with two, which are a count and lines of 6 and of 10 bytes. As there,
    a meaning that points past the start of the tables of actions is not a verb.
    """
    actions, unread = [], []
    for verb in sorted(set(verbs.tolist())):
        found = [word(tale.memory, verb)] if verb < end else None
        for at, size in ((verb + 4, 6), (verb + 6, 10)) if found else ():
            first = word(tale.memory, at)
            many = word(tale.memory, first) if first else 0
            if first + 2 + size * many > len(tale.memory):
                found = None
                break
            found += [word(tale.memory, first + 2 + size * n) for n in range(many)]
        actions += found or []
        unread += [] if found else [verb]
    actions = [a for a in actions if a != 65535]
    return {"format": "pointed", "actions": actions, "unread": unread}


def reference(path, tool):
    """What infodump reads of the grammar of a story."""
    done = subprocess.run([tool, "-g", path], capture_output=True, check=False)
    text = done.stdout.decode("latin-1")
    counts = re.findall(r"(?:Verb|Action table) entries = (\d+)", text)
    rows = [found.groups() for found in map(ROW.match, text.splitlines()) if found]
    return {
        "verbs": int(counts[0]) if counts else 0,
        "actions": int(counts[1]) if len(counts) > 1 else 0,
        "lines": len(re.findall(r"^ +\[(?!ffff )[0-9a-f ]+\] ", text, re.M)),
        "pre": [int(row[1], 16) for row in rows],
        "routines": [int(row[2], 16) for row in rows],
    }


def grammar(tale, found, verbs, known):
    """The verbs, syntax lines and action routines of a story, against those of infodump."""
    words = vocabulary(tale.info["dictionary"])
    bases = sorted({base for d in found for base in d["tables"]})
    numbers = set(words["verbs"].tolist())
    row = {"dictionary": words["format"], "words": len(words["verbs"])}
    row |= {"tables": bases, "reference": known}
    row |= {"verb_tables": verbs, "static": tale.info["map"]["static"]}
    if words["format"] == "classed":
        row |= pointed(tale, words["verbs"], min(bases, default=65536))
        numbers -= set(row["unread"])
    elif len(verbs) == 1 and numbers:
        row["missing"] = sorted(set(range(min(numbers), 256)) - numbers)
        row |= syntaxes(tale, words["verbs"], verbs[0])
    if len(bases) == 2:
        size = (bases[1] - bases[0]) // 2
        cells = [[word(tale.memory, b + 2 * n) for n in range(size)] for b in bases]
        starts = [
            [unpacked(tale.memory, v, 0x28) if v else 0 for v in c] for c in cells
        ]
        valid = [sum(a in tale.routines for a in cell) for cell in starts]
        row |= {"entries": size, "valid": valid}
        row |= {"empty": [cell.count(0) for cell in cells]}
        row |= {"routines": len(set(starts[0]) - {0}), "pre": len(set(starts[1]) - {0})}
        row["agree"] = [starts[0] == known["routines"], starts[1] == known["pre"]]
        row["bad"] = [
            [n, a]
            for cell in starts
            for n, a in enumerate(cell)
            if a and a not in tale.routines
        ]
    return row | {"verbs": len(numbers)}


def irreducible(entry, edges):
    """Whether a flow graph has a cycle that is entered at more than one place.

    It is None without a cycle. A graph is reducible if it has none without the edges whose
    target dominates their source.
    """
    graph = nx.DiGraph(edges)
    graph.add_node(entry)
    if nx.is_directed_acyclic_graph(graph):
        return None
    above = nx.immediate_dominators(graph, entry)
    kept = nx.DiGraph()
    for source, target in graph.edges:
        at = source
        while at != target and above.get(at, at) != at:
            at = above[at]
        if at != target and source in above:
            kept.add_edge(source, target)
    return not nx.is_directed_acyclic_graph(kept)


def flow(tale, funcs):
    """The routines whose flow is not reducible, by the instructions and by the p-code."""
    routines = tale.code["routines"]
    steps = [
        [(i["pc"], s) for i in r["code"] for s in i["successors"]] for r in routines
    ]
    found = [irreducible(r["entry"], edges) for r, edges in zip(routines, steps)]
    lifts = [irreducible("^bb0", func.edges) for func in funcs]
    return {
        "routines": len(routines),
        "cyclic": len(routines) - found.count(None),
        "irreducible": [r["address"] for r, bad in zip(routines, found) if bad],
        "lifted": len(funcs),
        "lifted_cyclic": len(funcs) - lifts.count(None),
        "lifted_irreducible": [f.address for f, bad in zip(funcs, lifts) if bad],
    }


def measure(name, args):
    """Every measure of one story."""
    path = story(name)
    tale = opened(path)
    funcs = parse(lifted(name, path, args))
    chained = chains(tale, funcs)
    known = reference(path, args.infodump)
    return {
        "name": name,
        "version": tale.version,
        "exits": exits(tale),
        "chains": chained,
        "grammar": grammar(tale, chained["dispatchers"], chained["verb_tables"], known),
        "flow": flow(tale, funcs),
    }


def exit_row(row):
    """The forms of the exits of a story, with the number of exits that each reads."""
    found = row["exits"]
    forms = [f"{f['length']}: {f['form']} {f['count']}" for f in found["forms"]]
    unread = sum(f["count"] for f in found["forms"] if not f["form"])
    ways = len(found["directions"])
    return [row["name"], row["version"], found["dictionary"], ways] + [
        found["rooms"],
        len(found.get("elsewhere", [])),
        found["exits"],
        unread,
        "<br>".join(forms),
    ]


def chain_row(row):
    """The dispatcher of a story and the shares of what its object routines test."""
    found = row["chains"]
    total = sum(found["tests"].values())

    def joined(key):
        return "/".join(sorted({str(v) for d in found["dispatchers"] for v in d[key]}))

    return [row["name"], "/".join(str(d["routine"]) for d in found["dispatchers"])] + [
        joined("verb"),
        joined("properties"),
        f"{found['routines']}/{found['values']}",
        total,
        *[f"{100 * found['tests'][kind] / max(total, 1):.1f}" for kind in TESTS],
    ]


def grammar_row(row):
    """The grammar of a story as read here, and after a slash as infodump reads it."""
    found = row["grammar"]
    known = found["reference"]
    size = found.get("entries", 0)
    valid, empty = found.get("valid", ["", ""]), found.get("empty", ["", ""])
    return [row["name"], found["dictionary"], found.get("format")] + [
        f"{found['verbs']}/{known['verbs']}",
        f"{len(found.get('actions', []))}/{known['lines']}",
        f"{len(set(found.get('actions', [])))}/{size}/{known['actions']}",
        f"{found.get('routines', '')}/{len(set(known['routines']) - {0})}",
        f"{valid[0]}+{empty[0]}",
        f"{valid[1]}+{empty[1]}",
        "/".join(str(a)[0] for a in found.get("agree", [])),
    ]


def flow_row(row):
    """The routines of a story whose flow is not reducible."""
    found = row["flow"]
    return [row["name"], found["routines"], found["cyclic"]] + [
        len(found["irreducible"]),
        found["lifted"],
        found["lifted_cyclic"],
        len(found["lifted_irreducible"]),
        " ".join(map(str, found["irreducible"])),
    ]


def report(output):
    """The tables of the measures in a directory."""
    rows = [
        json.loads(p.read_text(encoding="utf-8")) for p in sorted(output.glob("*.json"))
    ]
    exit_ = "Story Version Dictionary Directions Rooms Elsewhere Exits Unread Forms"
    chain = "Story Dispatcher Verb Property Routines Tests " + " ".join(TESTS)
    words = "Story Dictionary Format Verbs Lines Actions Routines Valid Pre Agree"
    flows = "Story Routines Cyclic Irreducible Lifted Cyclic Irreducible Addresses"
    return "\n\n".join(
        [
            table(exit_.split(), [exit_row(r) for r in rows]),
            table(chain.split(), [chain_row(r) for r in rows]),
            table(words.split(), [grammar_row(r) for r in rows]),
            table(flows.split(), [flow_row(r) for r in rows]),
        ]
    )


def main():
    """Measure the named stories, or all of the catalog and Zork I, into one file each."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("names", nargs="*")
    parser.add_argument("--dezorkify", default="dezorkify")
    parser.add_argument("--image", default=IMAGE)
    parser.add_argument("--facts", type=Path, help="directory of analyzed p-code")
    parser.add_argument("--infodump", default="infodump")
    parser.add_argument("--report", action="store_true", help="print the tables")
    args = parser.parse_args()
    catalog = tomllib.loads(CATALOG.read_text("utf-8"))["fixtures"]
    names = args.names or sorted([*catalog, "zork1"])
    todo = [n for n in names if not (args.output / f"{n}.json").exists()]
    for name in tqdm([] if args.report else todo, desc="stories"):
        args.output.mkdir(parents=True, exist_ok=True)
        row = json.dumps(measure(name, args), indent=1)
        (args.output / f"{name}.json").write_text(row, encoding="utf-8")
    if args.report:
        print(report(args.output))


if __name__ == "__main__":
    main()

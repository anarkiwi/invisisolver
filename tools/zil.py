"""Compare ZIL state changes with lifted story IR."""

import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
import re
from zipfile import ZipFile

from fixturecache import Cache, Manifest
from lark import Lark, Transformer, UnexpectedInput
from tqdm import tqdm
from tools.dispatch import expand
from tools.transitions import transition
from tools.world import inventory
from tools.zil_ablation import ablate


@dataclass(frozen=True)
class Form:
    """Delimited source expression."""

    kind: str
    line: int
    items: tuple

    @property
    def head(self):
        """Operator name, if present."""
        return self.items[0] if self.items and isinstance(self.items[0], str) else ""


class Reader(Transformer):
    """Discard commented forms and keep string literals distinct from symbols."""

    def form(self, children):
        """Keep source positions on calls and lists."""
        opener, *items = children
        return Form(str(opener), opener.line, tuple(x for x in items if x is not None))

    def comment(self, _):
        """Consume one expression."""

    def start(self, items):
        """Select top-level calls."""
        return [x for x in items if isinstance(x, Form) and x.kind == "<"]

    def ATOM(self, token):  # pylint: disable=invalid-name
        """Fold symbolic names."""
        return str(token).upper()


PARSER = Lark(
    r"""
start: expr*
?expr: form | STRING | ATOM | comment
form: ANGLE expr* ">" | ROUND expr* ")" | SQUARE expr* "]"
comment: ";" expr
ANGLE: "<"
ROUND: "("
SQUARE: "["
STRING: /"(?:\\[\s\S]|[^"\\])*"/
ATOM: /(?:\\[\s\S]|[^\s<>\[\]();"\\])+/
%ignore /\s+/
""",
    parser="lalr",
    transformer=Reader(),
)


def read_archive(path):
    """Read source units without extracting or evaluating them."""
    units = {}
    assembly = []
    errors = {}
    with ZipFile(path) as archive:
        for name in tqdm(archive.namelist(), unit="file"):
            if name.lower().endswith((".zil", ".zap")):
                data = (
                    archive.read(name)
                    .decode("latin1")
                    .replace("\r\n", "\n")
                    .replace("\r", "\n")
                )
                if name.lower().endswith(".zil"):
                    try:
                        units[name] = PARSER.parse(data)
                    except UnexpectedInput as exc:
                        errors[name] = exc.line
                        units[name] = prefix(data, exc.pos_in_stream)
                else:
                    assembly.append(data.upper())
    return units, "\n".join(assembly), errors


def prefix(data, end):
    """Retain complete top-level forms before a damaged expression."""
    depth = stop = 0
    for token in PARSER.lex(data[:end]):
        if token in ("<", "(", "["):
            depth += 1
        if token in (">", ")", "]"):
            depth -= 1
            if depth == 0:
                stop = token.end_pos
    return PARSER.parse(data[:stop])


def word(data, offset):
    """Read a big-endian header or table word."""
    return int.from_bytes(data[offset : offset + 2], "big")


def spelling(data, at):
    """Decode lower-case V3 dictionary stems, including shifted hyphens."""
    chars = []
    shift = False
    for off in (at, at + 2):
        for bits in (10, 5, 0):
            code = word(data, off) >> bits & 31
            if code == 5:
                shift = True
            elif code >= 6:
                alphabet = (
                    " \n0123456789.,!?_#'\"/\\-:()"
                    if shift
                    else "abcdefghijklmnopqrstuvwxyz"
                )
                chars.append(alphabet[code - 6])
                shift = False
            else:
                raise ValueError("unsupported dictionary stem")
    return "".join(chars)


def adjectives(data):
    """Index ZIL adjective numbers by their dictionary addresses."""
    base = word(data, 8)
    header = base + 1 + data[base]
    size = data[header]
    start = header + 3
    return {
        data[i + 5 + int(data[i + 4] & 3 != 2)]: i
        for i in range(start, start + size * word(data, header + 1), size)
        if data[i + 4] & 32
    }


def symbols(zap, fields):
    """Check compiler object links and literal globals against V3 memory."""
    rows = [s.split(",") for s in re.findall(r"\.OBJECT\s+(\S+)", zap)]
    objects = {row[0]: i for i, row in enumerate(rows, 1)}
    count = sum(key.startswith("parent:") for key in fields)
    if not rows or len(objects) != len(rows) or count != len(rows):
        return {}, {}, "object count or layout unavailable"
    for i, row in enumerate(rows, 1):
        if [objects.get(x, 0 if x == "0" else None) for x in row[3:6]] != [
            fields[f"{link}:{i}"]["initial"] for link in ("parent", "sibling", "child")
        ]:
            return {}, {}, "object links differ"
    slots = {}
    for i, (name, value) in enumerate(re.findall(r"\.GVAR\s+([^\s=]+)=([^\s]+)", zap)):
        if f"global:{i}" not in fields or (
            re.fullmatch("-?[0-9]+", value)
            and fields[f"global:{i}"]["initial"] != int(value) % 65536
        ):
            return {}, {}, "global initializers differ"
        slots[name] = i
    constants = {
        name: int(n) % 65536
        for name, n in re.findall(r"(?m)^\s*([^\s=]+)=(-?\d+)\s*$", zap)
    }
    return slots, constants | objects, None


def addresses(zap, story, ir):
    """Follow aligned call operands, including routine-valued arguments."""
    bodies = dict(re.findall(r"\.FUNCT\s+([^,\s]+)(.*?)(?=\.FUNCT|\Z)", zap, re.S))
    todo = [
        (name, word(story, 6) - 1)
        for name, body in bodies.items()
        if re.search(r"(?m)^START::", body)
    ]
    bound = {}
    while todo:
        name, pc = todo.pop()
        if name in bound:
            if bound[name] != pc:
                raise ValueError(f"conflicting routine binding for {name}")
            continue
        bound[name] = pc
        function = ir["functions"].get(str(pc), {})
        calls = sorted(
            (e for e in function.get("effects", []) if e["op"] == "call"),
            key=lambda e: e["pc"],
        )
        source = [
            args.split(",")
            for args in re.findall(r"(?:^|\s)CALL[ \t]+([^\s>]+)", bodies[name], re.M)
        ]
        if list(map(len, source)) != [len(e["args"]) for e in calls]:
            continue
        for names, call in zip(source, calls):
            todo.extend(
                (arg, value["word"] * 2)
                for arg, value in zip(names, call["args"])
                if arg in bodies and "word" in value
            )
    return bound


OPS = {
    "MOVE": "move",
    "REMOVE": "remove",
    "FSET": "set_attribute",
    "FCLEAR": "clear_attribute",
    "PUTP": "store_property",
    "PUT": "store_word",
    "PUTB": "store_byte",
    "SETG": "store_global",
}
EXPR = {
    "+": "add",
    "-": "sub",
    "*": "mul",
    "EQUAL?": "eq_any",
    "==?": "eq_any",
    "IN?": "inside",
    "G?": "signed_gt",
    "L?": "signed_lt",
    "ZERO?": "zero",
    "FSET?": "attribute",
    "LOC": "parent",
    "GET": "word_at",
    "GETB": "byte_at",
    "GETP": "property",
}


def changes(items, guards=()):
    """Enumerate effects and the branch decisions required to reach them."""
    for node in items:
        if not isinstance(node, Form):
            continue
        if node.head == "COND":
            path = guards
            for arm in node.items[1:]:
                if isinstance(arm, Form) and arm.items:
                    test, *body = arm.items
                    yield from changes([test], path)
                    if test == "T":
                        yield from changes(body, path)
                        break
                    yield from changes(body, path + ((test, True),))
                    path += ((test, False),)
        elif node.head in ("AND", "OR"):
            path = guards
            for arg in node.items[1:]:
                yield from changes([arg], path)
                path += ((arg, node.head == "AND"),)
        else:
            if node.kind == "<" and node.head in OPS:
                yield node, guards
            yield from changes(node.items, guards)


def expression(node, slots, constants):
    """Lower a supported source expression to a structural key."""
    if isinstance(node, Form):
        if not node.items:
            return ("word", 0)
        return (
            EXPR[node.head],
            *(expression(x, slots, constants) for x in node.items[1:]),
        )
    if re.fullmatch("-?[0-9]+", node):
        return ("word", int(node) % 65536)
    if node.startswith(",") and node[1:] in slots:
        return ("global", slots[node[1:]])
    return ("word", constants[node.removeprefix(",")])


def lifted(value, function, seen=frozenset()):
    """Resolve SSA references while ignoring read locations."""
    if "global" in value:
        return ("global", value["global"]["slot"])
    if "word" in value:
        return ("word", value["word"])
    ref = value.get("ref")
    if ref is None or ref in seen:
        return None
    definition = function["defs"][str(ref)]
    return (
        definition["op"],
        *(lifted(x, function, seen | {ref}) for x in definition["args"]),
    )


def match(node, guards, bindings, function, used):
    """Require a distinct IR site with matching arguments and guard polarity."""
    try:
        op, expected, required = signature(node, guards, *bindings)
    except (KeyError, IndexError) as exc:
        return {"status": "unresolved", "symbol": str(exc)}
    status = "missing"
    for effect in function["effects"]:
        pc = effect["pc"]
        if (
            pc in used
            or effect["op"] != op
            or expected != [lifted(x, function) for x in effect["args"]]
        ):
            continue
        update = transition(function, effect)
        actual = [
            (lifted(guard["value"], function), guard["nonzero"])
            for guard in update["guards"]
        ]
        if all(pair in actual for pair in required):
            used.add(pc)
            return {
                "status": "matched",
                "pc": pc,
                "target": update["target"],
                "value": update["value"],
            }
        status = "guard_mismatch"
    return {"status": status}


def signature(node, guards, slots, constants):
    """Normalize effect and source conditions."""
    args = list(node.items[1:])
    op = OPS[node.head]
    if node.head == "SETG":
        op = {op: slots[args.pop(0)]}
    expected = [expression(x, slots, constants) for x in args]
    required = []
    for test, truth in guards:
        if isinstance(test, Form) and test.head == "NOT":
            test = test.items[1]
            truth = not truth
        required.append((expression(test, slots, constants), truth))
    return op, expected, required


def compare(units, ir, bound, bindings, only=None):
    """Account for every supported state change, including unmapped routines."""
    sites = []
    counts = Counter()
    used = set()
    for filename, forms in units.items():
        for form in forms:
            counts[form.head] += 1
            if form.head != "ROUTINE":
                continue
            if only and form.items[1] != only:
                continue
            function = ir["functions"].get(str(bound.get(form.items[1])))
            for node, path in changes(form.items[3:]):
                result = (
                    match(node, path, bindings, function, used)
                    if function
                    else {"status": "unbound"}
                )
                sites.append(
                    {
                        "file": filename,
                        "line": node.line,
                        "routine": form.items[1],
                        "op": node.head,
                        "guards": len(path),
                        **result,
                    }
                )
    return {
        "declarations": counts,
        "sites": sites,
        "summary": Counter(s["status"] for s in sites),
        "events": [
            e
            for e in ir.get("event_rules", [])
            if e["effect"] in used and e["update"] in used
        ],
    }


def unique(pairs):
    """Keep unambiguous keys only."""
    groups = defaultdict(set)
    for key, value in pairs:
        groups[key].add(value)
    return {
        key: next(iter(values)) for key, values in groups.items() if len(values) == 1
    }


def grammar_bindings(units, ir):
    """Propose action handlers from unambiguous V3 verb and arity pairs."""
    actions = unique(
        ((word.upper()[:6], row["arity"]), row["routine"])
        for row in ir["grammar"]["forms"]
        for template in row["templates"]
        for word in ir["grammar"]["verbs"].get(str(template["verb"]), [])
    )
    declarations = []
    for forms in units.values():
        for form in forms:
            if form.head == "SYNTAX" and "=" in form.items:
                end = form.items.index("=")
                key = (form.items[1][:6], form.items[:end].count("OBJECT"))
                declarations.append((key, form.items[end + 1]))
    return unique(
        (handler, actions[key])
        for key, handler in unique(declarations).items()
        if key in actions
    )


def handlers(solver, path, story, fields, zap):
    """Expand dispatch targets and any additional verified compiler roots."""
    options = ["--handlers"]
    ir, roots = expand(solver, path, story, fields, options)
    compiler = {}
    if zap and "entry" in roots.get(word(story, 6) - 1, ()):
        compiler = addresses(zap, story, ir)
        extra = set(compiler.values()) - set(map(int, ir["functions"]))
        if extra:
            options.extend(f"--routine={pc:x}" for pc in sorted(extra))
            ir, _ = expand(solver, path, story, fields, options)
    return ir, compiler


def audit(solver, path, units, zap, only):
    """Cross-check compiler metadata before following procedure pointers."""
    story = path.read_bytes()
    fields = inventory(story)
    slots, constants, issue = symbols(zap, fields)
    ir, compiler = handlers(solver, path, story, fields, "" if issue else zap)
    bound = grammar_bindings(units, ir) | compiler
    report = compare(units, ir, bound, (slots, constants), only)
    report.update(
        story_sha256=ir["story_sha256"],
        release=word(story, 2),
        serial=story[18:24].decode("ascii"),
        layout_issue=issue,
        bindings=bound,
        global_slots=slots,
    )
    return report, ir


def main(argv=None):
    """Print a private JSON audit."""
    manifest = Manifest.load("tests/zil.toml")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", choices=list(dict(manifest.items())))
    parser.add_argument("--story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--only", type=str.upper)
    parser.add_argument("--solution", type=Path)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args(argv)
    entry = manifest[args.name]
    cache = Cache()
    path = args.story or (
        cache.resolve(Manifest.load("tests/infocom.toml")["suspended"])
        if args.name == "suspended_mac"
        else Path(f"target/{args.name}.z3")
    )
    units, zap, errors = read_archive(cache.resolve(entry))
    report, ir = audit(args.solver, path, units, zap, args.only)
    report.update(
        source_sha256=entry.sha256, archive=entry.filename, partial_files=errors
    )
    if args.solution:
        report["ablation"] = ablate(units, ir, args.solution)
    print(json.dumps(report, indent=2))
    failed = set(report["summary"]) != {"matched"} or (errors and not args.only)
    return int(bool(args.strict and failed))


if __name__ == "__main__":
    raise SystemExit(main())

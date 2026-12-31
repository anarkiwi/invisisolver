"""Recover noun visibility and lighting from V3 operand origins and branch guards."""

from dataclasses import dataclass


def _unique(values):
    choices = set(values)
    return choices.pop() if len(choices) == 1 else None


def _target(ins):
    targets = ins.get("call", {}).get("targets")
    return targets[0] if targets and len(targets) == 1 else None


def _closure(roots, edges):
    seen = set(roots)
    pending = list(seen)
    while pending:
        for target in edges.get(pending.pop(), ()):
            if target not in seen:
                pending.append(target)
                seen.add(target)
    return seen


def _parser(bodies):
    """Transitive direct callees of input routines."""
    roots = [k for k, body in bodies.items() if any(i["op"] == "sread" for i in body)]
    callees = {
        k: [_target(i) for i in body if i["op"] == "call"] for k, body in bodies.items()
    }
    return {k: bodies[k] for k in _closure(roots, callees) if k in bodies}


def _constant(arg):
    return arg.get("small", arg.get("large"))


def _guards(ins, index, op, when):
    for guard in ins.get("guards", ()):
        test = index[guard["pc"]]
        if guard["when"] == when and test["op"] == op:
            yield test


def _tests(body):
    for ins in body:
        if ins["op"] == "test_attr" and ins["origins"][0] == [{"variable": 1}]:
            yield ins


def _recursive(body, key, index, links):
    """Self calls whose first argument comes exclusively from the specified links."""
    for ins in body:
        if _target(ins) == key and len(ins["operands"]) > 1:
            args = ins["origins"][1]
            if args and all(
                "result" in a and index[a["result"]]["op"] in links for a in args
            ):
                yield ins


def _access(parser, index):
    """A closed parent prevents a successful recursive ascent."""
    for key, body in parser.items():
        for call in _recursive(body, key, index, {"get_parent"}):
            parent = call["origins"][1]
            if any(
                index[origin["result"]]["origins"][0] != [{"variable": 1}]
                for origin in parent
            ):
                continue
            for test in _guards(call, index, "test_attr", True):
                if test["origins"][0] == parent and test["branch"] == {
                    "when": False,
                    "to": "rfalse",
                }:
                    yield _constant(test["operands"][1])


def _alternatives(body, index, subject):
    """Two attribute tests share a success edge and otherwise skip to the sibling."""
    for test in body:
        if test["op"] != "test_attr" or test["origins"][0] != subject:
            continue
        branch = test["branch"]
        other = index.get(test["next"], {})
        if (
            branch["when"]
            and other.get("op") == "test_attr"
            and other["origins"][0] == subject
        ):
            reject = other["branch"]
            if (
                not reject["when"]
                and other["next"] == branch["to"]
                and {"result": reject["to"]} in subject
                and index[reject["to"]]["op"] == "get_sibling"
            ):
                yield (_constant(test["operands"][1]), _constant(other["operands"][1]))


def _filters(parser, index):
    """Match predicates applied to children in the recursive noun search."""
    for key, body in parser.items():
        for call in _recursive(body, key, index, {"get_child", "get_sibling"}):
            child = call["origins"][1]
            for ins in body:
                target = _target(ins)
                if (
                    target != key
                    and target in parser
                    and ins["origins"][1:2] == [child]
                ):
                    predicate = parser[target]
                    if any(
                        i["op"] == "get_prop_addr"
                        and i["origins"][0] == [{"variable": 1}]
                        for i in predicate
                    ):
                        yield key, predicate, tuple(_alternatives(body, index, child))


def _visibility(parser, index, opened):
    hidden, filters, alternatives = set(), set(), set()
    scanners = set()
    for scanner, predicate, pairs in _filters(parser, index):
        scanners.add(scanner)
        for test in _tests(predicate):
            arg = test["operands"][1]
            if test["branch"] == {"when": True, "to": "rfalse"}:
                hidden.add(_constant(arg))
            if (
                test["branch"] == {"when": True, "to": "rtrue"}
                and arg.get("variable", 0) >= 16
            ):
                filters.add(arg["variable"])
        for pair in pairs:
            if opened is not None and opened in pair:
                alternatives.update(set(pair) - {opened})
    return _unique(hidden), _unique(alternatives), filters, scanners


def _forwarders(parser, scanners):
    """Include wrappers forwarding their first argument to the noun scanner."""
    callers = {}
    for key, body in parser.items():
        for ins in body:
            if _target(ins) is not None and ins["origins"][1:2] == [[{"variable": 1}]]:
                callers.setdefault(_target(ins), set()).add(key)
    return _closure(scanners, callers)


def _room_guards(parser, index, room, scanners):
    """Globals whose zero value skips a room search."""
    for body in parser.values():
        for ins in body:
            if _target(ins) in scanners and ins["operands"][1:2] == [
                {"variable": room}
            ]:
                for test in _guards(ins, index, "jz", False):
                    variable = test["operands"][0].get("variable", 0)
                    if variable >= 16:
                        yield variable


def _positive_bits(body, index):
    """A room flag either returns true directly or sets a returned local to true."""
    outputs = {ins["operands"][0].get("variable") for ins in body if ins["op"] == "ret"}
    positives = set()
    for ins in body:
        if ins["op"] == "store":
            slot, value = map(_constant, ins["operands"])
            if slot is not None and slot in outputs and value == 1:
                positives.update(
                    t["pc"] for t in _guards(ins, index, "test_attr", True)
                )
    for test in _tests(body):
        if test["pc"] in positives or test["branch"] == {"when": True, "to": "rtrue"}:
            yield _constant(test["operands"][1])


def _lighting(parser, index, room, filters, scanners):
    """The room predicate sets a noun filter to the same bit tested on its room argument."""
    searches = _forwarders(parser, scanners)
    gates = set(_room_guards(parser, index, room, searches))
    for body in parser.values():
        for call in body:
            predicate = parser.get(_target(call))
            if (
                _target(call) not in searches
                or call["store"] not in gates
                or call["operands"][1:2] != [{"variable": room}]
            ):
                continue
            attrs = set(_positive_bits(predicate, index))
            for ins in predicate:
                if ins["op"] == "store":
                    slot, bit = map(_constant, ins["operands"])
                    if slot in filters and bit in attrs and bit is not None:
                        yield bit, call["store"], _target(call)


def _risk(bodies, index, slot, target):
    """A random draw conditional on both the old and recomputed globals being zero."""
    for body in bodies.values():
        for ins in body:
            if ins["op"] == "random":
                tests = [test["origins"][0] for test in _guards(ins, index, "jz", True)]
                if [{"variable": slot}] in tests and any(
                    _target(call) == target
                    and call["store"] == slot
                    and [{"result": call["pc"]}] in tests
                    for call in body
                ):
                    yield ins["pc"]


@dataclass(init=False)
class Scope:
    """Only unique interpretations are exposed. Global numbers are raw VM variables."""

    open: int | None
    hidden: int | None
    transparent: int | None
    light: int | None
    lit_global: int | None
    dark_random: tuple[int, ...]

    def __init__(self, ir):
        bodies = {r["id"]: r["instructions"] for r in ir["routines"]}
        parser = _parser(bodies)
        index = {i["pc"]: i for body in bodies.values() for i in body}
        self.open = _unique(_access(parser, index))
        self.hidden, self.transparent, filters, scanners = _visibility(
            parser, index, self.open
        )
        room = _unique(
            index[r["at"]]["operands"][0].get("variable")
            for r in ir.get("exits", {}).get("readers", ())
        )
        self.light, self.lit_global, target = _unique(
            _lighting(parser, index, room, filters, scanners)
        ) or (None, None, None)
        self.dark_random = (
            tuple(_risk(bodies, index, self.lit_global, target))
            if target is not None
            else ()
        )

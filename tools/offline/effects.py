"""Lift command-local IR writes and retain the guards of their supporting paths."""

from collections import defaultdict
from dataclasses import dataclass
from typing import NamedTuple

ROOM = ("room",)


class Literal(NamedTuple):
    """A constraint on a state field."""

    key: tuple
    value: int
    positive: bool = True


@dataclass(frozen=True)
class Action:
    """One dispatch path with simultaneous projected updates."""

    text: str
    pc: int
    requires: tuple[Literal, ...]
    effect: tuple
    extra: tuple = ()
    omissions: tuple = ()

    @property
    def writes(self):
        """All changes on this path."""
        return (self.effect, *self.extra)

    @property
    def source(self):
        """Room binding of this action."""
        return next(v for k, v, _ in self.requires if k == ROOM)


def _term(arg, bindings):
    if "variable" in arg:
        return bindings.get(arg["variable"])
    value = arg.get("small", arg.get("large"))
    return {"fixed": value} if value is not None else None


def _write(ins, bindings):
    args = [_term(arg, bindings) for arg in ins["operands"]]
    match ins["op"], args:
        case "store", [{"fixed": var}, {"fixed": value}] if 16 <= var <= 255:
            return ("global", var, value)
        case "clear_attr" | "set_attr", [obj, {"fixed": bit}] if obj:
            return ("flag", obj, bit, int(ins["op"] == "set_attr"))
        case "insert_obj", [obj, parent] if obj and parent:
            return ("parent", obj, parent)
        case "remove_obj", [obj] if obj:
            return ("parent", obj, {"fixed": 0})
        case "put_prop", [obj, {"fixed": prop}, {"fixed": value}] if obj:
            return ("property", obj, prop, value)
    return None


def _segments(body):
    """Partition linear instruction sequences at branches, calls and joins."""
    segment = []
    for ins in body:
        if segment and (
            segment[-1]["next"] != ins["pc"]
            or segment[-1].get("guards") != ins.get("guards")
        ):
            yield segment
            segment = []
        segment.append(ins)
        if ins.get("branch") or ins["op"] in {
            "call",
            "jump",
            "ret",
            "rtrue",
            "rfalse",
            "print_ret",
        }:
            yield segment
            segment = []
    if segment:
        yield segment


def _handler_guard(ins, when, bindings):
    args = [_term(arg, bindings) for arg in ins["operands"]]
    if not all(args):
        return None
    match ins["op"], args:
        case "je", [left, *choices] if choices:
            return {"equal": [left, choices, when]}
        case "jin", [obj, parent]:
            return {"parent": [obj, parent, when]}
        case "test_attr", [obj, {"fixed": bit}]:
            return {"flag": [obj, bit, when]}
    return None


def _handlers(ir):
    result = defaultdict(set)
    for obj in ir["objects"]:
        for field in obj.get("fields", []):
            if location := field.get("candidate_routine"):
                result[location].add(obj["id"])
    return result


def _global_patterns(body, receivers, bindings, forms):
    """Object handlers whose only visible effect is a global assignment."""
    ops = {i["pc"]: i for i in body}
    for ins in body:
        if ins["op"] != "store" or not (write := _write(ins, bindings)):
            continue
        tests = [
            _handler_guard(ops[g["pc"]], g["when"], bindings)
            for g in ins.get("guards", ())
        ]
        actions = [
            args[1]
            for t in tests
            if t and (args := t.get("equal")) and args[0] == "action" and args[2]
        ]
        if not actions:
            continue
        for index, form in forms.items():
            if {"fixed": form["action"]} not in actions[0]:
                continue
            for receiver in receivers:
                conditions = [t for t in tests if t] + [
                    {"equal": ["direct", [{"fixed": receiver}], True]}
                ]
                yield {
                    "syntax": index,
                    "pc": ins["pc"],
                    "change": {"global": write[1:]},
                    "conditions": conditions,
                }


def _index(ir, forms, patterns):
    bindings = {
        int(k): v[0] for k, v in ir["dependencies"]["bindings"].items() if len(v) == 1
    }
    bindings[16] = "room"
    receivers = _handlers(ir)
    blocks = {}
    for routine in ir["routines"]:
        body = routine["instructions"]
        if routine["id"] in receivers:
            patterns.extend(
                _global_patterns(body, receivers[routine["id"]], bindings, forms)
            )
        for group in _segments(body):
            changes = tuple(c for ins in group if (c := _write(ins, bindings)))
            for ins in group:
                blocks[ins["pc"]] = changes
    return blocks


def templates(ir, links):
    """Attach concrete co-writes to indexed IR interaction patterns."""
    forms = links["forms"].copy()
    for n, row in enumerate(ir.get("syntax", {}).get("alternatives", ())):
        if str(n) not in forms:
            forms[str(n)] = {**row, "verbs": [a["text"] for a in row["aliases"]]}
    patterns = list(links["patterns"])
    blocks = _index(ir, forms, patterns)
    for pattern in patterns:
        ((kind, args),) = pattern["change"].items()
        focus = (kind, *args)
        changes = tuple(c for c in blocks.get(pattern["pc"], ()) if c != focus)
        yield pattern, forms[str(pattern["syntax"])], (focus, *changes)


def arrivals(ir):
    """Recover entry hook arguments from a status-room update and property call."""
    for routine in ir["routines"]:
        body = routine["instructions"]
        if not any(
            i["op"] == "store" and i["operands"][:1] == [{"small": 16}] for i in body
        ):
            continue
        for read, call in zip(body, body[1:]):
            if read["op"] != "get_prop" or call["op"] != "call":
                continue
            args = call["operands"]
            if args[:1] != [{"variable": read["store"]}]:
                continue
            match read["operands"], args[1:]:
                case [{"variable": 16}, {"small": prop}], [{"small": arg}]:
                    yield prop, arg


def _callbacks(ir):
    bodies = {b["id"]: {i["pc"]: i for i in b["instructions"]} for b in ir["routines"]}
    for prop, arg in arrivals(ir):
        for obj in ir["objects"]:
            for field in obj.get("fields", ()):
                if field.get("property") == prop and (
                    ops := bodies.get(field.get("candidate_routine"))
                ):
                    yield obj["id"], arg, ops


def _entry_tests(ins, ops, arg):
    guards = []
    matched = False
    for guard in ins.get("guards", ()):
        test = ops[guard["pc"]]
        when = guard["when"]
        match test["op"], test["operands"]:
            case "je", [{"variable": 1}, *values] if values:
                choices = [v.get("small", v.get("large")) for v in values]
                if (arg in choices) != when or (not when and None in choices):
                    return None
                matched = True
            case "test_attr", [{"small": obj}, {"small": bit}]:
                guards.append(Literal(("flag", obj, bit), int(when)))
            case _:
                return None
    return tuple(guards) if matched else None


def hooks(ir):
    """Flag changes on room entry with local argument and attribute guards."""
    for room, arg, ops in _callbacks(ir):
        for ins in ops.values():
            if ins["op"] not in ("set_attr", "clear_attr"):
                continue
            guards = _entry_tests(ins, ops, arg)
            if guards is not None and (change := _write(ins, {})):
                yield room, guards, (("flag", change[1]["fixed"], change[2]), change[3])


def reaches(body, pc, roles, bindings):
    """Check a receiver's CFG with dispatch roles bound, leaving mutable tests open."""
    bound = {var: roles[role] for var, role in bindings.items() if role in roles}
    return permits(body, pc, bound, {}, {})


def relocations(ir):
    """Find nullary grammar actions calling the movement procedure with a room constant."""
    bodies = {r["id"]: r["instructions"] for r in ir["routines"]}
    movement = {
        r
        for r, body in bodies.items()
        if any(
            i["op"] == "store" and i["operands"] == [{"small": 16}, {"variable": 1}]
            for i in body
        )
    }
    for form in ir.get("syntax", {}).get("alternatives", ()):
        if form["arity"] or not form["aliases"]:
            continue
        handler = (form.get("handler") or {}).get("address")
        ops = {i["pc"]: i for i in bodies.get(handler, ())}
        for pc, ins in ops.items():
            if not movement.intersection(ins.get("call", {}).get("targets") or ()):
                continue
            match ins["operands"]:
                case [_, {"small": target}, *_]:
                    for source in _sources(ins, ops):
                        yield source, target, form["aliases"][0]["text"], pc


def _sources(ins, ops):
    for guard in ins.get("guards", ()):
        test = ops[guard["pc"]]
        if guard["when"] and test["op"] == "je":
            match test["operands"]:
                case [{"variable": 16}, *choices]:
                    yield from (a["small"] for a in choices if "small" in a)


def intruders(ir):
    """Subjects a room's entry hook can move directly into that room."""
    for room, arg, ops in _callbacks(ir):
        for ins in ops.values():
            match ins["op"], ins["operands"]:
                case "insert_obj", [{"small": obj}, {"variable": 16}]:
                    for guard in ins.get("guards", ()):
                        test = ops[guard["pc"]]
                        if (
                            guard["when"]
                            and test["op"] == "je"
                            and test["operands"] == [{"variable": 1}, {"small": arg}]
                        ):
                            yield room, obj


def _outcome(ins, bound, parents, flags):
    values = [
        a.get("small", a.get("large", bound.get(a.get("variable"))))
        for a in ins["operands"]
    ]
    if None in values:
        return None
    match ins["op"], values:
        case "je", [first, *choices] if choices:
            return first in choices
        case "jin", [obj, parent] if obj in parents:
            return parents[obj] == parent
        case "test_attr", [obj, bit]:
            return flags.get((obj, bit))
    return None


def permits(ops, pc, bound, parents, flags):
    """Does a route to the write survive known subject, room and ownership tests?"""
    if not ops or pc not in ops:
        return True
    todo = [min(ops)]
    seen = set()
    while todo:
        at = todo.pop()
        if at == pc:
            return True
        if at in seen or at not in ops:
            continue
        seen.add(at)
        i = ops[at]
        outcome = _outcome(i, bound, parents, flags)
        if outcome is None:
            todo.extend(i.get("successors", ()))
        else:
            branch = i["branch"]
            todo.append(branch["to"] if branch["when"] == outcome else i["next"])
    return False

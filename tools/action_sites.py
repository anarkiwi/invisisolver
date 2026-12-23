"""Static action effects for V3 grammar handlers and their direct helpers.

Roles describe parser globals at the site, assuming stable bindings. Guards
are dominating branch outcomes at the original reads. They do not establish
entry preconditions, successful execution or the last write to a field.
Indirect calls, deeper calls and unresolved operands are omitted.
"""

from collections import defaultdict

from tools.transitions import transition


def global_stores(fn):
    """Index direct global stores by instruction."""
    return {
        e["pc"]: e
        for e in fn["effects"]
        if isinstance(e["op"], dict) and "store_global" in e["op"]
    }


def _slot(atom):
    return atom.get("global", {}).get("slot")


def _definition(fn, atom):
    return fn["defs"].get(str(atom.get("ref")), {})


def _paths(functions, root):
    """Visit only literal packed addresses, retaining the caller context."""
    yield root, None
    for effect in functions[root]["effects"]:
        if effect["op"] == "call" and "word" in effect["args"][0]:
            owner = 2 * effect["args"][0]["word"]
            if owner in functions and owner != root:
                yield owner, effect


def _transfers(functions, templates):
    transfers = defaultdict(set)
    for root, forms in templates.items():
        for owner, _ in _paths(functions, root):
            fn = functions[owner]
            for e in fn["effects"]:
                if e["op"] != "move":
                    continue
                obj, dest = e["args"]
                direct = _slot(obj)
                if direct is None:
                    continue
                if "get <direct>" in forms:
                    transfers["get"].add((direct, _slot(dest)))
                if "drop <direct>" in forms:
                    expr = _definition(fn, dest)
                    if expr.get("op") == "parent":
                        transfers["actor"].add((direct, _slot(expr["args"][0])))
                    else:
                        transfers["room"].add((direct, _slot(dest)))
                if root == owner and "put <direct> in <indirect>" in forms:
                    transfers["indirect"].add((direct, _slot(dest)))
    return transfers


def _roles(functions, templates):
    """Unify the GET recipient with the owner of DROP's destination."""
    transfers = _transfers(functions, templates)
    heads = {d for d, _ in transfers["get"]}
    if len(heads) != 1:
        return {}
    direct = heads.pop()
    transfers["actor"] &= transfers["get"]
    roles = {direct: "direct"}
    for role in ("actor", "room", "indirect"):
        slots = {s for d, s in transfers[role] if d == direct and s is not None}
        if len(slots) == 1:
            slot = slots.pop()
            if slot in roles:
                return {}
            roles[slot] = role
    return roles


def _value(fn, atom, roles):
    if "word" in atom:
        return atom["word"]
    expr = _definition(fn, atom)
    if expr.get("op") == "parent" and roles.get(_slot(expr["args"][0])) == "actor":
        return "room"
    return roles.get(_slot(atom))


def _condition(fn, test, roles):
    """Resolve exact equalities, never disjunctions or negative membership."""
    expr = _definition(fn, test["value"])
    truth = test["nonzero"]
    while expr.get("op") == "zero":
        truth = not truth
        expr = _definition(fn, expr["args"][0])
    op = expr.get("op")
    args = expr.get("args", [])
    if op == "parent" and not truth:
        obj = _value(fn, args[0], roles)
        return [obj, "parent", 0] if obj is not None else None
    if len(args) != 2:
        return None
    left, right = (_value(fn, a, roles) for a in args)
    if (
        op == "attribute"
        and left is not None
        and isinstance(right, int)
        and 0 <= right < 32
    ):
        return [left, right, int(truth)]
    if truth and op == "inside" and None not in (left, right):
        return [left, "parent", right]
    if truth and op == "eq_any":
        for atom, value in zip(args, (right, left)):
            read = _definition(fn, atom)
            if read.get("op") == "parent" and value is not None:
                obj = _value(fn, read["args"][0], roles)
                if obj is not None:
                    return [obj, "parent", value]
    return None


def _guards(fn, effect, roles):
    guards, skipped = [], []
    for test in transition(fn, effect)["guards"]:
        condition = _condition(fn, test, roles)
        if condition is None:
            skipped.append(test["pc"])
        elif condition not in guards:
            guards.append(condition)
    return guards, skipped


def _sites(functions, root, roles):
    for owner, call in _paths(functions, root):
        fn = functions[owner]
        outer, unknown = _guards(functions[root], call, roles) if call else ([], [])
        for effect in fn["effects"]:
            op = effect["op"]
            if op not in ("move", "remove", "set_attribute", "clear_attribute"):
                continue
            if op == "remove":
                obj, value = _value(fn, effect["args"][0], roles), 0
            else:
                obj, value = (_value(fn, a, roles) for a in effect["args"])
            if obj is None or value is None:
                continue
            if op not in ("move", "remove") and not (
                isinstance(value, int) and 0 <= value < 32
            ):
                continue
            guards, skipped = _guards(fn, effect, roles)
            yield {
                "pc": effect["pc"],
                "op": op,
                "object": obj,
                "value": value,
                "guards": outer + guards,
                "owner": owner,
                "path": [call["pc"]] if call else [],
                "skipped_guards": unknown + skipped,
            }


def handler_index(ir):
    """Index grammar roots and infer parser roles from transfer handlers."""
    functions = {int(k): v for k, v in ir["functions"].items()}
    templates = defaultdict(set)
    for form in ir["grammar"]["forms"]:
        templates[form["routine"]].update(
            t["template"] for t in form["templates"] if t["template"]
        )
    roles = _roles(functions, {k: v for k, v in templates.items() if k in functions})
    return functions, templates, roles


def compile_sites(ir, callbacks=()):
    """Index candidate writes by handler address without command traces."""
    functions, templates, roles = handler_index(ir)
    return {
        root: list(_sites(functions, root, roles)) if root in functions else []
        for root in templates.keys() | set(callbacks)
    }


def open_bit(ir, sites=None):
    """Infer a unique open flag from a guarded direct-object OPEN write."""
    if sites is None:
        sites = compile_sites(ir)
    bits = {
        e["value"]
        for form in ir["grammar"]["forms"]
        if any(t["template"] == "open <direct>" for t in form["templates"])
        for e in sites[form["routine"]]
        if e["op"] == "set_attribute"
        and e["object"] == "direct"
        and ["direct", e["value"], 0] in e["guards"]
    }
    return next(iter(bits)) if len(bits) == 1 else None


def _exchange_form(fn, form, roles):
    """A paired move sends the indirect object to the direct object's old parent."""
    moves = [e for e in fn["effects"] if e["op"] == "move"]
    for put in moves:
        item, dest = put["args"]
        read = _definition(fn, dest)
        if roles.get(_slot(item)) != "indirect" or read.get("op") != "parent":
            continue
        if roles.get(_slot(read["args"][0])) != "direct":
            continue
        if any(
            read["pc"] < take["pc"] < put["pc"]
            and [roles.get(_slot(arg)) for arg in take["args"]] == ["direct", "actor"]
            for take in moves
        ):
            for template in form["templates"]:
                if template["syntax"][6] == 2:
                    yield template["template"]


def exchanges(ir, callbacks):
    """Index literal containment tests in callbacks of possible replacement parts."""
    functions, _, roles = handler_index(ir)
    forms = ir["grammar"]["forms"]
    commands = sorted(
        {
            t
            for f in forms
            if f["arity"] == 2 and f["routine"] in functions
            for t in _exchange_form(functions[f["routine"]], f, roles)
        }
    )
    if not commands:
        return []
    pairs = []
    for obj, owners in callbacks.items():
        for owner in owners:
            for expr in functions.get(owner, {}).get("defs", {}).values():
                if expr["op"] == "inside" and all("word" in a for a in expr["args"]):
                    old, parent = expr["args"]
                    pairs.append([obj, old["word"], parent["word"], commands])
    return pairs

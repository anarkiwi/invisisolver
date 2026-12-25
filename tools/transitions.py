"""Index persistent V3 reads, state updates and required predicates in lifted SSA."""

from collections import defaultdict, deque

LINKS = ("parent", "child", "sibling")
TABLES = {"word_at": 2, "byte_at": 1, "store_byte": 1, "store_word": 2}
TARGETS = {
    "set_attribute": "attribute",
    "clear_attribute": "attribute",
    "store_property": "property",
    "move": "parent",
    "remove": "parent",
    "inside": "parent",
}
TESTS = {"zero", "eq_any", "signed_gt", "signed_lt", "inside", "has_bits"}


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


def location(expr):
    """Return a concrete field or a pattern with unresolved operand positions."""
    op, args = expr["op"], expr["args"]
    if isinstance(op, dict):
        return f"global:{op['store_global']}" if "store_global" in op else None
    if op in ("variable", "store_variable"):
        return "global:*"
    if op in TABLES:
        width = TABLES[op]
        base, index = args[:2]
        if "global" in base:
            return f"array:{base['global']['slot']}:{index.get('word','*')}:{width}"
        address = "*"
        if "word" in base and "word" in index:
            address = (base["word"] + width * index["word"]) % 65536
        return f"table:{address}:{width}"
    kind = TARGETS.get(op, op)
    if kind in (*LINKS, "attribute", "property"):
        operands = args[: 1 if kind in LINKS else 2]
        return ":".join([kind, *(str(a.get("word", "*")) for a in operands)])
    return None


def source(fn, atom):
    """Identify a direct load, preserving symbolic fields."""
    if "global" in atom:
        return f"global:{atom['global']['slot']}"
    if "ref" in atom:
        expr = fn["defs"][str(atom["ref"])]
        if expr["op"] != "inside":
            return location(expr)
    return None


def dependencies(fn, values):
    """Walk expression DAGs including loop joins and call arguments."""
    pending = list(values)
    seen = set()
    while pending:
        atom = pending.pop()
        if "global" in atom:
            yield source(fn, atom)
        if "result" in atom:
            yield f"result:{atom['result']}"
        if "input" in atom:
            yield f"input:{atom['input']}"
        if "ref" in atom and atom["ref"] not in seen:
            seen.add(atom["ref"])
            expr = fn["defs"][str(atom["ref"])]
            if key := location(expr):
                yield key
            pending.extend(expr["args"])


def update(effect):
    """Return the new field value, including implicit writes."""
    op = effect["op"]
    if op in ("set_attribute", "clear_attribute", "remove"):
        return {"word": int(op == "set_attribute")}
    return effect["args"][-1]


def controls(fn, pc):
    """Collect every branch that can decide whether an instruction runs."""
    blocks = {at: key for key, pcs in fn.get("blocks", {}).items() for at in pcs}
    pending = [pc]
    tests = set()
    while pending:
        for test, _ in fn.get("control", {}).get(blocks.get(pending.pop()), []):
            if test not in tests:
                tests.add(test)
                pending.append(test)
    return tests


def transition(fn, effect):
    """Preserve operand expressions and dominating branch outcomes."""
    guards = []
    for pc, truth in fn["guards"].get(str(effect["pc"]), []):
        guards.append(
            {"pc": pc, "nonzero": truth, "value": fn["tests"][str(pc)]["value"]}
        )
    return {
        **effect,
        "target": location(effect),
        "value": update(effect),
        "guards": guards,
        "depends": sorted(set(dependencies(fn, effect["args"]))),
        "requires": sorted(set(dependencies(fn, [g["value"] for g in guards]))),
        "influences": sorted(
            set(
                dependencies(
                    fn,
                    [
                        fn["tests"][str(test)]["value"]
                        for test in controls(fn, effect["pc"])
                    ],
                )
            )
        ),
    }


def comparisons(fn, expr):
    """Bind each literal to the tested field, never to a nested operand."""
    op, args = expr["op"], expr["args"]
    if not isinstance(op, str) or op not in TESTS:
        return
    if op == "inside":
        if "word" in args[1]:
            yield location(expr), args[1]["word"]
        return
    if op == "zero":
        if key := source(fn, args[0]):
            yield key, 0
        return
    for right in args[1:]:
        left = args[0]
        for read, literal in ((left, right), (right, left)):
            if "word" in literal and (key := source(fn, read)):
                yield key, literal["word"]


def reads(fn):
    """Index load PCs, including global values embedded in other expressions."""
    for expr in fn["defs"].values():
        if key := location(expr):
            yield key, expr["pc"]
    operands = [a for e in [*fn["defs"].values(), *fn["effects"]] for a in e["args"]]
    operands.extend(test["value"] for test in fn["tests"].values())
    operands.extend(
        exit_["return"] for exit_ in fn["exits"].values() if "return" in exit_
    )
    for atom in operands:
        if "global" in atom:
            yield source(fn, atom), atom["global"]["at"]


def patterns(key):
    """Address a concrete field through direct and indirect selectors."""
    kind, *parts = key.split(":")
    if kind == "array":
        yield f"array:{parts[0]}:*:{parts[2]}"
    if kind in LINKS or kind == "global":
        yield kind + ":*"
    if kind in ("attribute", "property", "table"):
        yield f"{kind}:*:{parts[1]}"
        if kind != "table":
            yield f"{kind}:{parts[0]}:*"
            yield f"{kind}:*:*"


def accesses(ir):
    """Summarize read and write sites, retaining unresolved target families."""
    access = defaultdict(lambda: defaultdict(set))
    writes = []
    copies = defaultdict(set)
    for root, fn in ir["functions"].items():
        for key, pc in reads(fn):
            access[key]["read"].add(pc)
        stored = {e["pc"]: location(e) for e in fn["effects"] if location(e)}
        for expr in fn["defs"].values():
            for key, value in comparisons(fn, expr):
                access[key]["tested"].add(value)
            if (
                expr["pc"] in stored
                and expr["op"] in ("signed_lt", "signed_gt")
                and "word" in expr["args"][1]
            ):
                access[stored[expr["pc"]]]["tested"].add(expr["args"][1]["word"])
        for effect in fn["effects"]:
            key = location(effect)
            if not key:
                continue
            row = transition(fn, effect)
            access[key]["write"].add(effect["pc"])
            if effect["op"] in ("move", "remove"):
                row["relinks"] = ["child:*", "sibling:*"]
                for link in row["relinks"]:
                    access[link]["write"].add(effect["pc"])
            writes.append({"routine": int(root), **row})
            value = row["value"]
            if "word" in value:
                access[key]["assigned"].add(value["word"])
            elif origin := source(fn, value):
                copies[origin].add(key)
            else:
                access[key]["computed"].add(effect["pc"])
    return writes, access, copies


def storage(key, field, count):
    """Type and inclusive representable bounds for each field."""
    kind = key.split(":")[0]
    if kind == "attribute":
        return "bool", 1
    if kind in LINKS:
        return "object", count
    return f"u{field['width']*8}", (1 << (8 * field["width"])) - 1


def enrich(fields, access, copies, count):
    """Propagate candidate literals across field copies, including cycles."""
    seeds = [(key, field["initial"]) for key, field in fields.items()]
    for key, field in fields.items():
        field["type"], field["max"] = storage(key, field, count)
        for pattern in patterns(key):
            if pattern in access:
                field.setdefault("selectors", []).append(pattern)
                if pattern in copies:
                    copies[key].add(pattern)
                if "write" in access[pattern]:
                    copies[pattern].add(key)
    seeds.extend(
        (key, n) for key, row in access.items() for n in row.get("assigned", ())
    )
    for key, values in propagate(seeds, copies).items():
        if key in fields:
            field = fields[key]
            field["candidates"] = sorted(
                {
                    n & ((1 << (8 * field["width"])) - 1)
                    for n in values
                    if field["type"] != "object" or n <= count
                }
            )
    for key, row in access.items():
        if key in fields:
            fields[key].update({name: sorted(values) for name, values in row.items()})

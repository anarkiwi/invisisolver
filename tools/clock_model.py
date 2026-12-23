"""Identify a V3 timer queue by SSA identity of its countdown and callback row."""

from tools.dispatch import registrations, table_keys
from tools.symbolic import structure
from tools.transitions import reads


def definition(fn, atom):
    """Resolve a local SSA expression if the operand references one."""
    return fn["defs"].get(str(atom.get("ref")), {})


def countdowns(fn):
    """Find in-place subtractions of a literal or variable tick from a table word."""
    for store in fn["effects"]:
        if store["op"] != "store_word":
            continue
        base, column, value = store["args"]
        update = definition(fn, value)
        if update.get("op") == "sub":
            read = definition(fn, update["args"][0])
            if read.get("op") == "word_at" and read["args"] == [base, column]:
                yield base, column, value, update["args"]


def _dispatches(fn, tables):
    for call in fn["effects"]:
        if call["op"] != "call" or len(call["args"]) != 1:
            continue
        load = definition(fn, call["args"][0])
        if load.get("op") != "word_at":
            continue
        base, column = load["args"]
        if any(tables.get(k) for k in table_keys(fn, load["args"])) and any(
            row == base and timer != column for row, timer, *_ in countdowns(fn)
        ):
            return True
    return False


def dispatcher(ir):
    """Return a unique routine dispatching registered callbacks from timer rows."""
    functions = ir["functions"]
    tables = registrations(functions)
    roots = [int(k) for k, fn in functions.items() if _dispatches(fn, tables)]
    return roots[0] if len(roots) == 1 else None


def _reaching(fn, graph, starts, stores):
    """Collect possible last local assignments before any parser action."""
    pending = list(starts)
    seen = set()
    while pending:
        block, stop = pending.pop()
        for pc in reversed(fn["blocks"][str(block)][:stop]):
            if pc in stores:
                yield stores[pc]
                break
        else:
            if block == fn["entry"]:
                yield None
            for prev in graph.predecessors(block):
                if prev not in seen:
                    seen.add(prev)
                    pending.append((prev, None))


def _defaults(fn, calls, clock):
    graph, _ = structure(fn)
    starts = [
        (int(block), i)
        for block, pcs in fn["blocks"].items()
        for i, pc in enumerate(pcs)
        if pc in calls
    ]
    result = {}
    slots = {int(k.split(":")[1]) for k, _ in reads(clock) if k.startswith("global:")}
    for slot in slots:
        stores = {
            e["pc"]: e["args"][0].get("word")
            for e in fn["effects"]
            if e["op"] == {"store_global": slot}
        }
        if stores:
            values = set(_reaching(fn, graph, starts, stores))
            if len(values) == 1 and None not in values:
                result[slot] = values.pop()
    return result


def clock_context(ir, perform):
    """Find a parser passing a global action, its clock site and local defaults."""
    target = dispatcher(ir)
    if target is None:
        return None
    functions = ir["functions"]
    matches = []
    for root, fn in functions.items():
        calls = [e for e in fn["effects"] if e["op"] == "call"]
        actions = [e for e in calls if 2 * e["args"][0].get("word", 0) == perform]
        if any(len(e["args"]) > 1 and "global" in e["args"][1] for e in actions):
            sites = {e["pc"] for e in actions}
            matches.extend(
                (int(root), e["pc"], sites)
                for e in calls
                if e["args"] == [{"word": target // 2}]
            )
    if len(matches) != 1:
        return None
    owner, pc, sites = matches[0]
    return owner, pc, _defaults(functions[str(owner)], sites, functions[str(target)])

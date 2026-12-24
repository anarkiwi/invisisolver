"""Specialize literal command bindings against immutable V3 object flags."""

from collections import defaultdict

from tools import dispatch, exchange, finite, transitions, victory_slice


def room_nouns(ir, fields, data):
    """Recover the dictionary entry paired with each local handler."""
    result = defaultdict(set)
    for key, packed in dispatch.table_handlers(ir, fields):
        field = fields[key]
        room = int(key.split(":")[1])
        for shift in range(0, field["width"] * 8, 32):
            pair = field["initial"] >> shift
            address = (pair >> 16) & 65535
            if pair & 65535 == packed and 0 < address <= len(data) - 4:
                noun = exchange.spelling(data, address)
                if noun:
                    result[2 * packed, room].add(noun)
    return result


def fixed_attributes(index, state, rules):
    """Exclude literal stores, selector aliases and generated assignments."""
    writes = set(index.writers)
    for rule in rules:
        writes.update(rule["effects"])
    return {
        key: value
        for key, value in state.items()
        if key.startswith("attribute:")
        and key not in writes
        and writes.isdisjoint(transitions.patterns(key))
    }


def branch(fn, pc, roles, obj, fixed):
    """Evaluate direct-object flag tests only when their values cannot change."""
    atom = fn["tests"][str(pc)]["value"]
    expr = fn["defs"].get(str(atom.get("ref")), {})
    if expr.get("op") == "attribute":
        arg, bit = expr["args"]
        if roles.get(transitions.source(fn, arg)) == "direct":
            return fixed.get(f"attribute:{obj}:{bit.get('word')}")
    return None


def feasible(fn, roles, obj, fixed):
    """Reachable instructions after cutting impossible branches, including joins."""
    pending = [fn["entry"]]
    seen = set()
    while pending:
        block = pending.pop()
        if block in seen:
            continue
        pcs = fn["blocks"][str(block)]
        seen.update(pcs)
        pc = pcs[-1]
        value = branch(fn, pc, roles, obj, fixed) if str(pc) in fn["tests"] else None
        for edge, truth in finite.outcomes(fn, block):
            if "pc" in edge and (value is None or value == truth):
                pending.append(edge["pc"])
    return seen


def specialize(index, state, rules, excluded):
    """Separate nonproductive generic noun instances from concrete story guards."""
    excluded.update({"constant branch": [], "unsupported flag": []})
    rows = list(candidates(index, state, rules, excluded))
    facts = {(key, value) for row in rows for key, value in row["effects"].items()}
    for row in rows:
        if row.get("actions") and "exit" not in row:
            for field, values, yes in row.get("guards", ()):
                if (
                    not field.startswith("attribute:")
                    or not yes
                    or state[field] in values
                ):
                    continue
                obj = int(field.split(":")[1])
                if ["direct", [obj], True] in row.get("params", ()) and not any(
                    (field, v) in facts for v in values
                ):
                    excluded["unsupported flag"].append(
                        (row["routine"], row["pc"], field, values)
                    )
                    break
            else:
                yield row
        else:
            yield row


def candidates(index, state, rules, excluded):
    """Keep grounded action sites with at least one possible control path."""
    fixed = fixed_attributes(index, state, rules)
    reachable = {}
    for row in rules:
        if row.get("actions") and "exit" not in row:
            root = row["routine"]
            for role, items, yes in row.get("params", ()):
                if role == "direct" and yes and len(items) == 1:
                    key = root, items[0]
                    if key not in reachable:
                        reachable[key] = feasible(
                            index.functions[root], index.roles, items[0], fixed
                        )
                    if row["pc"] not in reachable[key]:
                        excluded["constant branch"].append((root, row["pc"], items[0]))
                        break
            else:
                yield row
        else:
            yield row


def calls(index):
    """Index direct calls with no unresolved preceding assignments."""
    edges = defaultdict(list)
    for root, fn in index.functions.items():
        paths = None
        for site in fn["effects"]:
            if site["op"] != "call" or len(site["args"]) != 1:
                continue
            child = site["args"][0].get("word", 0) * 2
            if child in index.functions:
                if paths is None:
                    paths = dict(finite.dominators(fn))
                if len(paths.get(site["pc"], ())) == 1:
                    edges[child].append((root, site["pc"]))
    return edges


def inherit(index, roles, row, root, pc):
    """Recover command guards on each caller, including physical co-location."""
    fn = index.functions[root]
    guards, params, gaps, _ = finite.conditions(fn, pc, roles, index.fields)
    present = list(row.get("present", ()))
    for address, yes in fn["guards"].get(str(pc), ()):
        expr = fn["defs"].get(str(fn["tests"][str(address)]["value"].get("ref")), {})
        if yes and expr.get("op") == "inside":
            obj, dest = expr["args"]
            if "word" in obj and dest.get("global", {}).get("slot") == 0:
                present.append(obj["word"])
                gaps.remove(address)
    return dict(
        row,
        routine=root,
        pc=pc,
        helper=[row["routine"], row["pc"]],
        guards=guards + row["guards"],
        params=params + row["params"],
        gaps=gaps + row.get("gaps", []),
        present=present,
    )


def grammar_calls(index, projection):
    """Carry a known verb through literal calls to its guarded write sites."""
    heads = defaultdict(set)
    for form in projection["forms"]:
        heads[form["action"]].add(form["routine"])
    edges = calls(index)
    for row in projection["rules"]:
        if not row.get("actions") or "exit" in row:
            continue
        roots = set().union(*(heads[action] for action in row["actions"]))
        pending = [(row, {row["routine"]})]
        while pending:
            item, path = pending.pop()
            if item["routine"] in roots:
                if len(path) > 1:
                    yield item
                continue
            for parent, pc in edges[item["routine"]]:
                if parent not in path:
                    pending.append(
                        (
                            inherit(index, projection["roles"], item, parent, pc),
                            path | {parent},
                        )
                    )


def argument_stores(index, roles, rules):
    """Ground parser-to-state copies at values demanded by other handlers."""
    targets = defaultdict(set)
    for row in rules:
        for key, values, _ in row.get("guards", ()):
            if not isinstance(values, dict):
                targets[key].update(values)
    for fn in index.functions.values():
        for guards in fn["guards"].values():
            for pc, truth in guards:
                field, values, _ = victory_slice.predicate(fn, pc, truth)
                if field in index.fields:
                    targets[field].update(values)
    for key, values in targets.items():
        for site, operand in index.writers.get(key, ()):
            source = operand.get("global", {}).get("slot")
            field = f"global:{source}"
            if roles.get(field) not in ("direct", "indirect", "number"):
                continue
            yield from stores(index, roles, site, (key, roles[field], values))


def stores(index, roles, site, request):
    """Retain caller tests on a literal parser assignment."""
    key, role, values = request
    owner, e, _ = index.sites[site]
    fn = index.functions[owner]
    guards, params, gaps, _ = finite.conditions(fn, e["pc"], roles, index.fields)
    if not any(role == "action" and yes for role, _, yes in params):
        return
    path = dict(finite.dominators(fn))[e["pc"]][:-1]
    for value in sorted(values):
        if value or role == "number":
            yield {
                "routine": owner,
                "pc": e["pc"],
                "guards": guards,
                "params": params + [[role, [value], True]],
                "effects": {key: value},
                "gaps": gaps,
                "prefix": path,
            }


def bind_prefix(index, row, room, direct, indirect):
    """Apply known preceding transfers at their resolved command location."""
    fn = index.functions[row["routine"]]
    args = {"direct": direct, "indirect": indirect}
    constants = {
        k: args[v][0] for k, v in index.roles.items() if v in args and len(args[v]) == 1
    }
    constants["global:0"] = room
    effects = {}
    guards = []
    for site in row["prefix"]:
        update = finite.assignment(fn, site, constants)
        if not update or update[0] not in index.fields or update[1] is None:
            return None
        field, value = update
        effects[field] = value
        if field.startswith("parent:") and value == room:
            guards.append([field, [room], False])
    return dict(row, effects=effects | row["effects"], guards=row["guards"] + guards)

"""Bind object-handler operations to the effects required by a plan."""

from tools import victory_slice


def bindings(guards, parser):
    """Intersect positive membership tests and remove excluded alternatives."""
    allowed = {}
    for field, values, positive in guards:
        if field and positive:
            key = parser.get(field, field)
            allowed.setdefault(key, set(values)).intersection_update(values)
    for field, values, positive in guards:
        key = parser.get(field, field)
        if not positive and key in allowed:
            allowed[key].difference_update(values)
    return {key: sorted(values) for key, values in allowed.items()}


def repetitions(index, fn, guards, pc):
    """Bound repeated unit increments by the guarded equality on entry state."""
    for field, values, positive in guards:
        if not positive or not field or not field.startswith("global:"):
            continue
        for effect in fn["effects"]:
            if effect["pc"] >= pc or effect["op"] != {"store_global": int(field[7:])}:
                continue
            expr = fn["defs"].get(str(effect["args"][0].get("ref")), {})
            if expr.get("op") == "add":
                source, delta = expr["args"]
                if source.get("global", {}).get("slot") == int(field[7:]) and delta == {
                    "word": 1
                }:
                    (target,) = values
                    return (target - index.fields[field]["initial"]) % 65536
    return 1


def writer(index, field, value):
    """Require one effect establishing the requested field value."""
    ((site, result),) = [
        (s, v) for s, v in index.writers[field] if value is None or v == {"word": value}
    ]
    return site, result


def producer(index, names, field, value=None):
    """Resolve a unique writer through its dispatch roots and parser guards."""
    site, result = writer(index, field, value)
    owner, effect, _ = index.sites[site]
    fn = index.functions[owner]
    guards = [
        victory_slice.predicate(fn, b, t) for b, t in fn["guards"][str(effect["pc"])]
    ]
    roles = bindings(guards, index.roles)
    roots = {
        int(label.split(":")[1])
        for label in index.roots[owner]
        if label.startswith("property:")
    }
    (direct,) = roots.intersection(roles.get("direct", roots))
    (tool,) = roles.get("indirect", [None])
    command = render(index, names, roles["action"], direct, tool)
    return {
        "site": site,
        "field": field,
        "result": result,
        "direct": direct,
        "tool": tool,
        "command": command,
        "guards": guards,
        "limit": repetitions(index, fn, guards, effect["pc"]),
    }


def render(index, names, actions, direct, tool):
    """Select a grammar template matching the bound object slots."""
    templates = [
        row["template"]
        for action in actions
        for row in index.actions[action]
        if "<direct>" in row["template"]
        and ("<indirect>" in row["template"]) == bool(tool)
    ]
    command = min(templates, key=lambda x: (len(x.split()), len(x), x)).replace(
        "<direct>", names[str(direct)].split()[-1]
    )
    if tool:
        command = command.replace("<indirect>", names[str(tool)].split()[-1])
    return command


def conversion(index, names, item):
    """Identify the input consumed in the closed output container."""
    op = producer(index, names, f"parent:{item}")
    box = op["result"]["word"]
    (material,) = [
        int(k.split(":")[1])
        for k, vs, pos in op["guards"]
        if k and k.startswith("parent:") and pos and vs == [box]
    ]
    if (f"attribute:{box}:11", [0], True) not in op["guards"]:
        raise ValueError("missing closed container guard")
    return dict(op, material=material, box=box, name=names[str(box)])

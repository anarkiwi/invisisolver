"""Bind object-handler operations to the effects required by a plan."""

from tools import location_events, victory_slice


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
                    return field, (target - index.fields[field]["initial"]) % 65536
    return None, 1


def writer(index, field, value):
    """Require one effect establishing the requested field value."""
    ((site, result),) = [
        (s, v) for s, v in index.writers[field] if value is None or v == {"word": value}
    ]
    return site, result


def producer(index, names, field, value=None):
    """Resolve a unique writer through its dispatch roots and parser guards."""
    site, result = writer(index, field, value)
    return operation(index, names, site, field, result)


def registration_site(index, site):
    """Follow an enabled callback back to its registering instruction."""
    owner = index.sites[site][0]
    delay = 0
    trigger = site
    if any(label.startswith("callback:") for label in index.roots[owner]):
        ((root, pc),) = (
            (root, pc)
            for root, pc, callback in location_events.registrations(index)
            if callback == owner
        )
        trigger = f"{root}:{pc}"
        delay = index.sites[trigger][1]["args"][2]["word"]
    return trigger, delay


def operation(index, names, site, field, result):
    """Bind the parser at the action site, including enabled timer registrations."""
    trigger, delay = registration_site(index, site)
    owner, effect = index.sites[trigger][:2]
    fn = index.functions[owner]
    guards = [
        victory_slice.predicate(fn, b, t) for b, t in fn["guards"][str(effect["pc"])]
    ]
    args = arguments(index, owner, guards)
    counter, limit = repetitions(index, fn, guards, effect["pc"])
    return {
        "site": site,
        "trigger": trigger,
        "delay": delay,
        "field": field,
        "result": result,
        "direct": args[0],
        "tool": args[1],
        "command": render(index, names, *args),
        "guards": guards,
        "limit": limit,
        "counter": counter,
    }


def arguments(index, owner, guards):
    """Intersect handler roots with the objects accepted by the parser."""
    roles = bindings(guards, index.roles)
    roots = {
        int(label.split(":")[1])
        for label in index.roots[owner]
        if label.startswith("property:")
    }
    (direct,) = roots.intersection(roles.get("direct", roots))
    (tool,) = roles.get("indirect", [None])
    return direct, tool, roles["action"]


def render(index, names, direct, tool, actions):
    """Select a grammar template matching the bound object slots."""
    templates = [
        row["template"]
        for action in actions
        for row in index.actions[action]
        if "<direct>" in row["template"]
        and ("<indirect>" in row["template"]) == bool(tool)
    ]
    noun = names[str(direct)]
    head = noun.split()[-1]
    if sum(name.endswith(" " + head) or name == head for name in names.values()) == 1:
        noun = head
    command = min(templates, key=lambda x: (len(x.split()), len(x), x)).replace(
        "<direct>", noun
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


def scalar_tests(index, op):
    """Group state tests separately from parser bindings and local increments."""
    tests = {}
    for field, values, positive in op["guards"]:
        if (
            field
            and field.startswith("global:")
            and field not in index.roles
            and field != op["counter"]
        ):
            tests.setdefault(field, []).append((values, positive))
    return tests


def prerequisites(index, names, op, active=()):
    """Regress unsatisfied scalar guards through unique literal setters."""
    if op["site"] in active:
        raise ValueError(("cyclic prerequisite", op["site"]))
    needs = []
    for field, tests in scalar_tests(index, op).items():

        def accepts(value, tests=tests):
            return all((value in values) == positive for values, positive in tests)

        if accepts(index.fields[field]["initial"]):
            continue
        (candidate,) = (
            (site, value)
            for site, value in index.writers[field]
            if "word" in value and accepts(value["word"])
        )
        child = operation(index, names, candidate[0], field, candidate[1])
        needs.append(prerequisites(index, names, child, (*active, op["site"])))
    return dict(op, requires=needs)


def discover(index, names, items, hidden):
    """Select reveal and creation operations from the requested inventory."""
    operations = {}
    for item in items:
        visibility = f"attribute:{item}:{hidden}"
        parent = f"parent:{item}"
        if index.fields[visibility]["initial"]:
            op = producer(index, names, visibility, 0)
        elif not index.fields[parent]["initial"]:
            if "word" in writer(index, parent, None)[1]:
                op = conversion(index, names, item)
            else:
                op = producer(index, names, parent)
        else:
            continue
        operations[item] = prerequisites(index, names, op)
    return operations

"""Recover container bounds and common consumable effects from handler IR."""

from tools import finite_plan, location_ir, location_load, transitions


def capacity(fn, roles, weight):
    """Read the indirect object's capacity from the handler's load comparison."""

    def prop(arg):
        expr = fn["defs"].get(str(arg.get("ref")), {})
        if expr.get("op") == "property":
            obj, slot = expr["args"]
            if roles.get(transitions.source(fn, obj)) == "indirect":
                return slot.get("word")
        return None

    for expr in fn["defs"].values():
        if expr["op"] != "signed_gt":
            continue
        left, right = expr["args"]
        sub = fn["defs"].get(str(left.get("ref")), {})
        if sub.get("op") == "sub" and prop(sub["args"][1]) == weight:
            return prop(right)
    return None


def carrier(compiler, state, obj):
    """Stow in an exempt container to reduce both counted load and direct items."""
    if len(compiler.loads) != 1 or not count_limit(compiler):
        return None
    load = compiler.loads[0]
    tree, counted, weight = location_load.forest(state, load)
    for form in compiler.forms:
        fn = compiler.index.functions.get(form["routine"])
        if not fn or not any(
            e["op"] == "move"
            and [compiler.roles.get(transitions.source(fn, a)) for a in e["args"]]
            == ["direct", "indirect"]
            for e in fn["effects"]
        ):
            continue
        prop = capacity(fn, compiler.roles, load["property"])
        if prop is None:
            continue
        for box in sorted(tree.contents[compiler.player].difference(counted)):
            limit = state.get(f"property:{box}:{prop}", 0)
            own = state.get(
                f"property:{box}:{load['property']}",
                state[f"default:{load['property']}"],
            )
            if limit and box != obj and weight(box) - own + weight(obj) <= limit:
                return box, form
    return None


def shared_removal(index, root):
    """Require a direct removal followed by a common sequence of non-text effects."""
    fn = index.functions[root]
    for effect in fn["effects"]:
        if (
            effect["op"] != "remove"
            or index.roles.get(transitions.source(fn, effect["args"][0])) != "direct"
        ):
            continue
        guards = fn["guards"][str(effect["pc"])]
        if all(
            e["op"] == "output" or fn["guards"][str(e["pc"])] == guards
            for e in fn["effects"]
            if e["pc"] >= effect["pc"]
        ):
            return effect["pc"]
    return None


def pools(compiler):
    """Group alternative direct operands that reset the same guarded field."""
    index = compiler.index
    for root, labels in index.roots.items():
        objects = sorted(
            {int(s.split(":")[1]) for s in labels if s.startswith("property:")}
        )
        if len(objects) < 2 or (pc := shared_removal(index, root)) is None:
            continue
        parents = {compiler.tree.parent.get(obj) for obj in objects}
        if len(parents) != 1 or not (parent := parents.pop()):
            continue
        for row in compiler.rules:
            if row["routine"] != root or row["pc"] <= pc or row.get("gaps") != [pc]:
                continue
            rule = finite_plan.Relation(row)
            if "direct" in rule.params or not location_ir.positive(rule, "action"):
                continue
            for key, test in rule.guards.items():
                if row["effects"].get(key) == 0 and not finite_plan.matches(0, test):
                    choices = {
                        obj: compiler.render(rule, parent, [obj], [], root)
                        for obj in objects
                    }
                    if all(choices.values()) and len(set(choices.values())) == len(
                        objects
                    ):
                        yield {
                            "routine": root,
                            "parent": parent,
                            "guards": row["guards"],
                            "reset": key,
                            "choices": choices,
                        }


def count_limit(compiler):
    """Find a direct-child count threshold guarding a random acquisition check."""
    functions = compiler.index.functions
    for fn in functions.values():
        if not any(
            e["op"] == "move" and e["args"][1] == {"word": compiler.player}
            for e in fn["effects"]
        ):
            continue
        calls = {e["pc"]: e["args"] for e in fn["effects"] if e["op"] == "call"}
        for expr, truth in random_guards(fn):
            if not truth or expr.get("op") != "signed_gt":
                continue
            left, right = expr["args"]
            args = calls.get(left.get("result"), [])
            if args[1:] != [{"word": compiler.player}] or "global" not in right:
                continue
            helper = functions.get(2 * args[0].get("word", 0), {})
            operations = [d["op"] for d in helper.get("defs", {}).values()]
            if all(op in operations for op in ("child", "sibling", "add")):
                return transitions.source(fn, right)
    return None


def random_guards(fn):
    """Read tests on paths that execute random draws."""
    for effect in fn["effects"]:
        if effect["op"] == "random":
            for pc, truth in fn["guards"][str(effect["pc"])]:
                value = fn["tests"][str(pc)]["value"]
                yield fn["defs"].get(str(value.get("ref")), {}), truth


def match(compiler, groups, command):
    """Bind a fixture's consumption window by common verb and noun only."""
    words = command.split()
    if len(words) >= 2:
        for pool in groups:
            if all(
                words[0] == cmd[0].split()[0]
                and words[-1] in compiler.lexicon[1].get(obj, ())
                for obj, cmd in pool["choices"].items()
            ):
                return pool
    return None

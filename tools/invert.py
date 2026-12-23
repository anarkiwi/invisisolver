"""Invert object write schemas without a command or successor parser state."""

from collections import defaultdict
from tools.action_model import ground, writes_for


def signature(row):
    """Identify an operation up to grammar aliases for a supplied actor."""
    return tuple(row[k] for k in ("routine", "direct", "indirect", "direction"))


def field(obj, slot):
    """Use the V3 inventory field namespace for object facts."""
    return f"parent:{obj}" if slot == "parent" else f"attribute:{obj}:{slot}"


def enabled(write, state):
    """Test the conjunction of extracted equalities at the prompt."""
    return all(state.get(field(o, f)) == v for o, f, v in write["guards"])


def pattern(site):
    """Retain role names as variables in both address and value positions."""
    op = site["op"]
    if op in ("move", "remove"):
        return site["object"], "parent", site["value"]
    return site["object"], site["value"], int(op == "set_attribute")


def unify(terms, actual, context):
    """Extend a consistent substitution, leaving unconstrained roles unbound."""
    roles = context.copy()
    for term, value in zip(terms, actual, strict=True):
        if isinstance(term, str) and term != "parent":
            term = roles.setdefault(term, value)
        if term != value:
            return None
    return roles


class Inverse:
    """Index candidate grammar actions by written slot and displacements by room."""

    def __init__(self, schema):
        self.schema = schema
        self.sites = defaultdict(list)
        self.exits = defaultdict(set)
        for root, arity in sorted(
            {(f["routine"], f["arity"]) for f in schema["forms"]}
        ):
            for site in schema["handlers"].get(str(root), ()):
                self.sites[pattern(site)[1]].append((root, arity, site))
        for key, row in schema["exits"].items():
            if row.get("to") and not ("door" in row or "condition" in row):
                self.exits[row["object"], row["to"]].add(int(key.split(":")[2]))

    def candidates(self, actor, state, changes):
        """Recover complete formal bindings witnessed by at least one net change."""
        room = state.get(f"parent:{actor}")
        for obj, slot, value in changes:
            if slot == "parent" and actor == obj:
                for direction in self.exits[room, value]:
                    yield None, None, None, direction
            for root, arity, site in self.sites[slot]:
                roles = unify(
                    pattern(site), (obj, slot, value), {"actor": actor, "room": room}
                )
                if not roles or not all(
                    k in roles for k in ("direct", "indirect")[:arity]
                ):
                    continue
                write = ground(site, roles)
                if write and enabled(write, state):
                    yield root, roles.get("direct"), roles.get("indirect"), None

    def exact(self, actor, state, candidates, changes):
        """Require all predicted changes under the same substitution to agree."""
        for routine, direct, indirect, direction in candidates:
            roles = {
                "actor": actor,
                "room": state.get(f"parent:{actor}"),
                "direct": direct,
                "indirect": indirect,
                "direction": direction,
                "routine": routine,
            }
            if active(writes_for(self.schema, roles), state) == changes:
                yield routine, direct, indirect, direction


def active(writes, state):
    """Project enabled writes onto non-idempotent object facts."""
    return {
        tuple(w["effect"])
        for w in writes
        if enabled(w, state) and state.get(field(*w["effect"][:2])) != w["effect"][-1]
    }

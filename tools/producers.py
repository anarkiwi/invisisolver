"""Ground missing V3 parent and flag writes using lifted grammar handlers."""

from collections import defaultdict
from functools import lru_cache
from hashlib import sha256

from tools.exchange import adjectives, spelling
from tools.world import inventory
from tools.zil import word


def _vocabulary(data, props):
    """Identify synonym fields by complete lists of noun dictionary addresses."""
    base = word(data, 8)
    header = base + 1 + data[base]
    step = data[header]
    start = header + 3
    nouns = {
        i
        for i in range(start, start + step * word(data, header + 1), step)
        if data[i + 4] & 128
    }
    for rows in props.values():
        if all(
            len(b) % 2 == 0 and all(word(b, i) in nouns for i in range(0, len(b), 2))
            for b in rows.values()
        ):
            for obj, b in rows.items():
                yield obj, tuple(
                    spelling(data, word(b, i)) for i in range(0, len(b), 2)
                )


@lru_cache(maxsize=4)
def object_vocabulary(data, labels):
    """Read object vocabulary once per story image."""
    props = defaultdict(dict)
    parents = {}
    for key, f in inventory(data).items():
        kind, obj, *rest = key.split(":")
        if kind == "parent":
            parents[int(obj)] = f["initial"]
        if kind == "property":
            start = f["address"]
            props[rest[0]][int(obj)] = data[start : start + f["width"]]
    nouns = dict(_vocabulary(data, props))
    adj = adjectives(data)
    labels = dict(labels)
    modifiers = {}
    for rows in props.values():
        if rows.keys() <= nouns.keys() and all(
            code in adj for b in rows.values() for code in b
        ):
            words = {
                obj: tuple(spelling(data, adj[code]) for code in b)
                for obj, b in rows.items()
            }
            if any(
                token.startswith(words[obj])
                for obj in rows
                for token in labels.get(str(obj), "").lower().split()
            ):
                modifiers.update(words)
    return parents, nouns, modifiers


def object_phrase(lexicon, obj, actor, room):
    """Prefer a local unambiguous noun, qualifying collisions with adjectives."""
    parents, nouns, modifiers = lexicon

    def visible(other):
        seen = set()
        while other and other not in seen:
            if other in (actor, room):
                return True
            seen.add(other)
            other = parents.get(other)
        return False

    words = nouns.get(obj, ())
    peers = [other for other in nouns if other != obj and visible(other)]
    for noun in words:
        if not any(noun in nouns[p] for p in peers):
            return noun
    for noun in words:
        for adj in modifiers.get(obj, ()):
            if not any(noun in nouns[p] and adj in modifiers.get(p, ()) for p in peers):
                return f"{adj} {noun}"
    return None


def _slot(arg):
    return arg.get("global", {}).get("slot")


def _transfers(ir):
    """Bind transfer roles from grammar heads and their reachable move sites."""
    sites = {
        e["pc"]: (root, fn, e["args"])
        for root, fn in ir["functions"].items()
        for e in fn["effects"]
        if e["op"] == "move"
    }
    for form in ir["grammar"]["forms"]:
        root = str(form["routine"])
        for row in form["templates"]:
            template = row["template"]
            if template not in (
                "get <direct>",
                "drop <direct>",
                "put <direct> in <indirect>",
            ):
                continue
            for pc in ir["summaries"].get(root, {}).get("moves", []):
                if pc not in sites:
                    continue
                owner, fn, (obj, dest) = sites[pc]
                if _slot(obj) is None or (form["arity"] == 2 and owner != root):
                    continue
                expr = fn["defs"].get(str(dest.get("ref")), {})
                if expr.get("op") == "parent":
                    dest = {"parent": _slot(expr["args"][0])}
                yield template, _slot(obj), dest


def _parent(moves, actor, room, target):
    """Unify GET's recipient with the owner of the DROP destination."""
    for text, dest in moves:
        if text.startswith("get ") and target == actor:
            if dest.get("word") == actor or any(
                verb.startswith("drop ")
                and "global" in dest
                and dest["global"]["slot"] == arg.get("parent")
                for verb, arg in moves
            ):
                yield text
        elif text.startswith("drop ") and target == room:
            if "global" in dest or any(
                verb.startswith("get ")
                and "global" in arg
                and _slot(arg) == dest.get("parent")
                for verb, arg in moves
            ):
                yield text
        elif (
            text.startswith("put ") and target not in (actor, room) and "global" in dest
        ):
            yield text


def _actions(ir, effect, actor, room):
    """Bind direct-object writes and reject unrelated side effects."""
    moves = list(_transfers(ir))
    direct = {slot for text, slot, _ in moves if text.startswith("get ")}
    if len(direct) != 1:
        return
    slot = direct.pop()
    field, mask = effect["field"], effect["mask"]
    if field == 4:
        if effect["after"] and mask == 255:
            yield from _parent(
                [(t, d) for t, s, d in moves if s == slot], actor, room, effect["after"]
            )
        return
    if not 0 <= field < 4 or not 0 < mask < 256 or mask.bit_count() != 1:
        return
    flag = field * 8 + 8 - mask.bit_length()
    op = "set_attribute" if effect["after"] & mask else "clear_attribute"
    for form in ir["grammar"]["forms"]:
        if form["arity"] != 1:
            continue
        fn = ir["functions"].get(str(form["routine"]), {})
        if any(
            e["op"] == op
            and _slot(e["args"][0]) == slot
            and e["args"][1].get("word") == flag
            for e in fn.get("effects", [])
        ):
            yield min(
                (t["template"] for t in form["templates"]),
                key=lambda t: (len(t.split()), len(t), t),
            )


def commands(story, ir, actor, room, effect):
    """Yield grounded commands for a single changed parent or attribute bit."""
    if effect["before"] == effect["after"] or effect["object"] == actor:
        return
    data = story.read_bytes()
    if sha256(data).hexdigest() != ir["story_sha256"]:
        raise ValueError("IR story mismatch")
    lexicon = object_vocabulary(data, tuple(ir["objects"].items()))
    obj = object_phrase(lexicon, effect["object"], actor, room)
    if not obj:
        return
    name = ir["objects"][str(actor)].lower()
    prefix = name + "," if name in lexicon[1].get(actor, ()) else ""
    for action in dict.fromkeys(_actions(ir, effect, actor, room)):
        command = action.replace("<direct>", obj)
        if "<indirect>" in command:
            dest = object_phrase(lexicon, effect["after"], actor, room)
            if not dest:
                continue
            command = command.replace("<indirect>", dest)
        yield prefix + command

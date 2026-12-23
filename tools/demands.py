"""Find missing object effects between totally ordered writes to a field."""

from collections import defaultdict
from itertools import pairwise

from tools import constraints, panel
from tools.world import inventory


def initial(story, turns):
    """Read parent bytes and individual attribute bits at the opening prompt."""
    values = {}
    for key, field in inventory(story.read_bytes()).items():
        if key.startswith("parent:"):
            values[int(key.split(":")[1]), 4, 255] = field["initial"]
        elif key.startswith("attribute:"):
            _, obj, bit = key.split(":")
            mask = field["mask"]
            values[int(obj), int(bit) // 8, mask] = field["initial"] * mask
    for change in panel.changes(turns[0]):
        values[change["object"], change["field"], change["mask"]] = change["after"]
    return values


def _fields(effect, actors):
    obj, field, mask = effect["object"], effect["field"], effect["mask"]
    if field == 4:
        if obj not in actors:
            yield obj, field, mask
    elif 0 <= field < 4:
        while mask > 0:
            bit = mask & -mask
            yield obj, field, bit
            mask ^= bit


def detect(model, boot):
    """Yield unexplained changes, their prior writer and consuming rule.

    A gap may reflect an unmodeled timer or an autonomous actor.
    """
    rules = model["rules"]
    actors = {actor for rule in rules for actor, _ in rule["locations"]}
    actors.update(rule["arrival"][0] for rule in rules if rule["arrival"])
    order = constraints.Reachability(constraints.graph(rules))
    by_id = {rule["id"]: rule for rule in rules}
    writes = defaultdict(list)
    for node in reversed(order.nodes):
        for effect in by_id[node]["changes"]:
            for key in _fields(effect, actors):
                writes[key].append((node, effect))
    for key, chain in writes.items():
        if any(not order.rows[a] & order.bit[b] for (a, _), (b, _) in pairwise(chain)):
            continue
        mask = key[2]
        value, prev = boot.get(key), None
        for node, effect in chain:
            need = effect["before"] & mask
            if value is not None and value != need:
                yield dict(effect, mask=mask, before=value, after=need), prev, node
            value, prev = effect["after"] & mask, node

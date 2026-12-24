"""Resolve carry limits at acquisition using the current containment forest."""

from collections import defaultdict
from tools import producers


def forest(state, load):
    """Index counted children and compute recursive item weights."""
    children = defaultdict(list)
    for key, parent in state.items():
        if key.startswith("parent:") and parent:
            obj = int(key.split(":")[1])
            if not state[f"attribute:{obj}:{load['excluded']}"]:
                children[parent].append(obj)
    prop = load["property"]

    def weight(obj):
        own = state.get(f"property:{obj}:{prop}", state[f"default:{prop}"])
        return own + sum(weight(child) for child in children[obj])

    return children[load["actor"]], weight


def unload(compiler, state, item, room, needs):
    """Minimize drops while preserving all remaining parent requirements."""
    if len(compiler.loads) != 1:
        return []
    load = compiler.loads[0]
    inventory, weight = forest(state, load)
    excess = weight(compiler.player) + weight(item) - state[f"global:{load['limit']}"]
    if excess <= 0:
        return []
    candidates = []
    for obj in inventory:
        field = f"parent:{obj}"
        if field in needs and room not in needs[field]:
            continue
        noun = producers.object_phrase(compiler.lexicon, obj, compiler.player, room)
        if noun:
            candidates.append(
                (weight(obj), compiler.initial[field] != compiler.player, obj, noun)
            )
    drops = []
    for mass, _, obj, noun in sorted(candidates, reverse=True):
        drops.append((obj, "drop " + noun))
        excess -= mass
        if excess <= 0:
            return drops
    return None

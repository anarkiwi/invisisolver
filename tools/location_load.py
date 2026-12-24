"""Resolve carry limits at acquisition using the current containment forest."""

from tools import containment, producers


def forest(state, load):
    """Index counted children and compute recursive item weights."""
    tree = containment.Forest(state)

    def counted(obj):
        return [
            child
            for child in tree.contents[obj]
            if not state[f"attribute:{child}:{load['excluded']}"]
        ]

    prop = load["property"]

    def weight(obj):
        own = state.get(f"property:{obj}:{prop}", state[f"default:{prop}"])
        children = counted(obj)
        extra = load.get("increment", 0) * (len(tree.contents[obj]) - len(children))
        return own + extra + sum(weight(child) for child in children)

    return tree, counted(load["actor"]), weight


def unload(compiler, state, item, room, needs):
    """Minimize drops while preserving all remaining parent requirements."""
    if len(compiler.loads) != 1:
        return []

    tree, inventory, weight = forest(state, compiler.loads[0])
    if tree.possesses(compiler.player, item):
        return []
    excess = (
        weight(compiler.player)
        + weight(item)
        - state[f"global:{compiler.loads[0]['limit']}"]
    )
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

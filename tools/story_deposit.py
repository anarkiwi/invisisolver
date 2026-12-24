"""Ground binary parser transfers for a demanded container inventory."""

from tools import producers


def transfers(index, grammar):
    """Identify handlers moving the direct object into the indirect object."""
    for form in grammar["forms"]:
        if form["arity"] != 2:
            continue
        root = form["routine"]
        for effect in index.functions.get(root, {}).get("effects", ()):
            if effect["op"] != "move":
                continue
            roles = [
                index.roles.get(f"global:{arg.get('global', {}).get('slot')}")
                for arg in effect["args"]
            ]
            if roles == ["direct", "indirect"]:
                yield form, effect["pc"]


def arcs(compiler, ir, budget):
    """Require custody and local access before depositing a requested item."""
    holder = budget["holder"]
    for form, pc in transfers(compiler.index, ir["grammar"]):
        templates = [
            row["template"]
            for row in form["templates"]
            if row["template"]
            and "<direct>" in row["template"]
            and "<indirect>" in row["template"]
        ]
        if not templates:
            continue
        for room in sorted(compiler.homes(holder)):
            container = producers.object_phrase(
                compiler.lexicon, holder, compiler.player, room
            )
            if not container:
                continue
            for item in budget["items"]:
                noun = producers.object_phrase(
                    compiler.lexicon, item, compiler.player, room
                )
                if not noun or item == holder:
                    continue
                command = (
                    templates[0]
                    .replace("<direct>", noun)
                    .replace("<indirect>", container)
                )
                key = f"parent:{item}"
                row = {
                    "routine": form["routine"],
                    "pc": pc,
                    "actions": [form["action"]],
                    "params": [["direct", [item], True], ["indirect", [holder], True]],
                    "guards": [
                        [key, [compiler.player], True],
                        [f"access:{holder}", [room], True],
                        *compiler.boundaries.get(holder, ()),
                    ],
                    "effects": {key: holder},
                }
                if arc := compiler.bind(row, room, (command,)):
                    yield arc

"""Check static transfer recovery against perturbed V3 predicates."""

from pathlib import Path

from tools import dispatch, room_map, story_inventory, world


def test_gate():
    """Recover changed item identities and reject an inverted custody branch."""
    story = Path("target/zork3.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    routes = room_map.compile_graph(ir, roots, fields)
    state = {"global:167": 35}

    def gates():
        return list(story_inventory.gates(ir, fields, routes, state))

    (gate,) = gates()
    assert gate["equipment"] == [13, 59, 77, 90, 111, 148, 213]
    assert (gate["source"], gate["target"]) == (105, 159)
    fn = ir["functions"][str(gate["predicate"])]
    first = fn["tests"][str(fn["entry"])]
    item = fn["defs"][str(first["value"]["ref"])]["args"][0]
    remaining = set(gate["equipment"]) - {item["word"]}
    item["word"] = 18
    (changed,) = gates()
    assert set(changed["equipment"]) == remaining | {18}
    first["nonzero"] = not first["nonzero"]
    assert not gates()

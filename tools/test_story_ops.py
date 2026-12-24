"""Check handler binding against changes to the lifted program."""

from pathlib import Path

import pytest

from tools import blind_zork1, dispatch, story_ops, victory_slice, world


def test_recipe():
    """Changing a tool guard must rewire the supplier and consumer."""
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    index = victory_slice.Slice(ir, roots, fields)
    names = ir["objects"]
    fn = index.functions[60586]

    def recipe():
        return story_ops.conversion(index, names, 192)

    assert recipe()["material"] == 60
    for expr in fn["defs"].values():
        if expr["pc"] == 60593:
            expr["args"][1]["word"] = 132
    op = recipe()
    assert op["command"].endswith(" shovel")
    jobs = blind_zork1.expeditions({192: op, 154: {"direct": 204}, 133: {"direct": 80}})
    assert (132, 95) in jobs[blind_zork1.dam][1] & jobs[blind_zork1.mine][0]
    fn["guards"]["60735"] = [g for g in fn["guards"]["60735"] if g[0] != 60598]
    with pytest.raises(ValueError, match="closed container"):
        recipe()
    dig = index.functions[62746]
    for expr in dig["defs"].values():
        if expr["pc"] == 62779:
            expr["args"][1]["word"] = 2
    assert story_ops.producer(index, names, "attribute:126:7", 0)["limit"] == 3


def test_intersection():
    """An excluded action cannot survive an enclosing dispatch test."""
    guards = [
        ("global:1", [1, 2, 3], True),
        ("global:1", [2, 3, 4], True),
        ("global:1", [2], False),
    ]
    assert story_ops.bindings(guards, {"global:1": "action"}) == {"action": [3]}


def test_callback_chain():
    """The hidden trophy demands a timer trigger and its missing enable flag."""
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        Path("target/release/invisisolver"), story, data, fields, ["--handlers"]
    )
    index = victory_slice.Slice(ir, roots, fields)

    def discover(items):
        return story_ops.discover(index, ir["objects"], items, hidden=7)

    assert not discover([92])
    drain = discover([229])[229]
    assert drain["delay"] == 8
    assert drain["tool"] == 236
    (button,) = drain["requires"]
    assert button["command"] == "push yellow button"
    assert button["field"] == "global:88"
    fields["global:88"]["initial"] = 1
    assert discover([229])[229]["requires"] == []
    fields["global:88"]["initial"] = 0
    index.writers["global:88"] = [(drain["site"], {"word": 1})]
    with pytest.raises(ValueError, match="cyclic prerequisite"):
        discover([229])
    fields["attribute:229:7"]["initial"] = 0
    assert not discover([229])

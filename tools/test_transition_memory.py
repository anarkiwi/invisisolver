"""Check lifted memory changes against native prompt deltas and V3 byte layouts."""

from pathlib import Path

import pytest

from tools import model, panel, transition_memory, world
from tools.transition_memory import Memory


@pytest.fixture(name="mem")
def shared_properties():
    """Three objects share one table with a long and a short property."""
    story = bytearray(656)
    story[0] = 3
    story[10:16] = bytes.fromhex("0220 0040 0290")
    for pos in (613, 622, 631):
        story[pos : pos + 2] = (633).to_bytes(2, "big")
    story[633:641] = bytes.fromhex("00 45 123456 01 78 00")
    return Memory(story, world.inventory(story))


def test_property(mem):
    """Read defaults and preserve aliasing, including long property suffixes."""
    assert [mem.load("next_property", [2, n]) for n in (0, 5, 1)] == [5, 1, 0]
    assert mem.load("property_address", [1, 5]) == 635
    assert mem.load("property_length", [635]) == 3
    assert mem.load("property_length", [0]) == 0
    mem.store("store_property", [1, 5, 0x789A])
    assert mem.read("property:3:5") == 0x789A56
    assert mem.load("property", [2, 5]) == 0x789A
    mem.store("store_property", [3, 1, 0x1234])
    assert mem.load("property", [1, 1]) == 0x34
    mem.write("default:2", 1234)
    assert mem.load("property_address", [1, 2]) == 0
    assert mem.load("property", [1, 2]) == 1234
    with pytest.raises(NotImplementedError):
        mem.store("store_property", [1, 2, 0])
    with pytest.raises(NotImplementedError):
        mem.load("property", [1, 0])


def test_table(mem):
    """Check wrapping addresses, shared attribute bytes and isolated branches."""
    fork = Memory(mem.data, mem.fields)
    fork.store({"store_global": 0}, [0xABCD])
    fork.store("store_byte", [65535, 66, 0x123])
    assert fork.load("word_at", [66, 65535]) == 0xAB23
    assert mem.read("global:0") == 0
    fork.store("store_word", [606, 0, 0xFF00])
    fork.store("clear_attribute", [1, 0])
    fork.store("set_attribute", [1, 15])
    assert fork.load("attribute", [1, 1]) == 1
    assert fork.load("byte_at", [606, 0]) == 127
    assert fork.load("word_at", [606, 0]) == 0x7F01
    assert fork.changed == {"global:0", "attribute:1:0", "attribute:1:15"}
    with pytest.raises(NotImplementedError):
        fork.store("store_word", [655, 0, 0])
    with pytest.raises(NotImplementedError):
        fork.load("byte_at", [656, 0])
    with pytest.raises(NotImplementedError):
        fork.store("call", [])
    with pytest.raises(NotImplementedError):
        fork.load("random", [])


def test_links(mem):
    """Unlink a non-head child and reject a broken sibling chain."""
    mem.store("move", [1, 3])
    mem.store("move", [2, 3])
    mem.store("move", [2, 3])
    assert mem.load("child", [3]) == 2
    assert mem.load("sibling", [2]) == 1
    mem.store("remove", [1])
    assert mem.load("inside", [1, 0]) == 1
    assert mem.load("sibling", [2]) == 0
    mem.write("sibling:2", 2)
    mem.write("parent:1", 3)
    with pytest.raises(NotImplementedError, match="sibling"):
        mem.store("remove", [1])


def test_vm():
    """Match all touched object links after pickup and drop in Planetfall."""
    story = Path("target/planetfall.z3")
    data = story.read_bytes()
    mem = Memory(data, world.inventory(data))
    turns = panel.replay_trace(
        Path("target/release/invisisolver"), story, 1, ["get card", "drop card"]
    )
    for dest, turn in zip((52, 56), turns[1:], strict=True):
        mem.changed.clear()
        mem.store("move", [102, dest])
        assert {k: mem.read(k) for k in mem.changed} == {
            k: value
            for k, _, value in model.deltas(turn)
            if k.split(":")[0] in ("parent", "child", "sibling")
        }


def test_physical_effects(mem):
    """A table access aliases fields and blind overwrites need no entry guard."""
    path = transition_memory.PathMemory(mem.data, mem.fields)
    path.store("store_byte", [635, 0, 0x12])
    assert path.load("word_at", [635, 0]) == 0x1234
    assert 635 not in path.inputs and path.inputs[636] == 0x34
    path.store("store_byte", [635, 0, 0xAB])
    writes = path.assignments(([1, 2, 3, 4], [1, 2, 3, 5]))
    assert writes[635] == 0xAB and writes[65539] == 5 and path.inputs[65539] == 4
    index = transition_memory.aliases(mem.fields)
    values = transition_memory.values(path, index, writes)
    assert values == {f"property:{o}:5": 0xAB3456 for o in [1, 2, 3]}

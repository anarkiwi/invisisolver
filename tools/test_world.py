"""Check V3 field locations, values and aliases."""

from pathlib import Path

import pytest

from tools.world import inventory


def _story():
    story = bytearray(656)
    story[0] = 3
    story[10:16] = bytes.fromhex("0220 0040 0290")
    story[542:546] = bytes.fromhex("ff01 1234")
    story[606:615] = bytes.fromhex("80000001 000002 0279")
    story[615:624] = bytes.fromhex("00000000 010300 0280")
    story[624:633] = bytes.fromhex("00000000 010000 0280")
    story[633:640] = bytes.fromhex("01 8000 3f abcd 00")
    story[640:654] = bytes.fromhex("00 e3 1122334455667788 01 88 00 00")
    return story


def test_fields():
    """Properties may be out of directory order and shared by objects."""
    fields = inventory(bytes(_story()))
    assert len(fields) == 240 + 31 + 3 * 35 + 5
    assert fields["global:239"] == {"address": 542, "width": 2, "initial": 65281}
    assert fields["default:1"]["initial"] == 0x1234
    assert fields["default:31"]["address"] == 604
    assert fields["parent:2"]["initial"] == 1
    assert fields["sibling:2"]["initial"] == 3
    assert fields["child:1"]["initial"] == 2
    assert fields["attribute:1:0"] == {
        "address": 606,
        "width": 1,
        "initial": 1,
        "mask": 128,
    }
    assert fields["attribute:1:1"]["initial"] == 0
    assert fields["attribute:1:31"] == {
        "address": 609,
        "width": 1,
        "initial": 1,
        "mask": 1,
    }
    assert fields["property:1:31"] == {"address": 637, "width": 2, "initial": 0xABCD}
    assert (
        fields["property:2:3"]
        == fields["property:3:3"]
        == {"address": 642, "width": 8, "initial": 0x1122334455667788}
    )
    assert fields["property:3:1"]["initial"] == 136


def test_duplicate():
    """Properties are resolved by the first matching header."""
    data = _story()
    data[652:655] = bytes([1, 99, 0])
    assert inventory(bytes(data))["property:2:1"]["initial"] == 136


@pytest.mark.parametrize(
    "address,value",
    [
        (0, 5),
        (10, 255),
        (13, 250),
        (14, 255),
        (610, 4),
        (614, 120),
        (633, 255),
        (640, 255),
        (641, 32),
        (652, 225),
    ],
)
def test_malformed(address, value):
    """Reject out-of-range fields, bad object links and invalid headers."""
    data = _story()
    data[address] = value
    with pytest.raises(ValueError):
        inventory(bytes(data))


def test_zork():
    """Check the pinned Zork I layout including overlapping global slots."""
    fields = inventory(Path("target/zork1.z3").read_bytes())
    assert fields["global:155"] == fields["default:1"]
    assert fields["attribute:1:14"]["initial"] == 1
    assert fields["parent:1"]["initial"] == 48
    assert fields["property:1:17"] == {"address": 3325, "width": 2, "initial": 20576}
    assert fields["child:250"]["address"] == 3307
    assert "child:251" not in fields

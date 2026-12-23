"""Check field discontinuities from retained rules and boot state."""

from pathlib import Path

from tools import demands, panel


def effect(before, after, obj=3, field=4, mask=255):
    """One masked native update."""
    return {
        "object": obj,
        "field": field,
        "mask": mask,
        "before": before,
        "after": after,
    }


def rule(index, requires, *effects):
    """A local action with a fixed actor guard."""
    return dict(
        panel.action("act", [[44, 1]], list(effects)), id=index, requires=requires
    )


def test_initial():
    """Overlay turn zero while ignoring later replay observations."""
    story = Path("target/zork1.z3")
    data = story.read_bytes()
    table = int.from_bytes(data[10:12], "big") + 62
    turns = [
        {
            "globals": [],
            "objects": [
                {
                    "id": 1,
                    "parent": [data[table + 4], 20],
                    "set": [1],
                    "cleared": [14],
                    "properties": [],
                }
            ],
        },
        {
            "globals": [],
            "objects": [
                {
                    "id": 1,
                    "parent": [20, 9],
                    "set": [],
                    "cleared": [1],
                    "properties": [],
                }
            ],
        },
    ]
    values = demands.initial(story, turns)
    assert values[1, 4, 255] == 20
    assert values[1, 0, 64] == 64
    assert values[1, 1, 2] == 0
    assert values[2, 4, 255] == data[table + 13]
    assert values[2, 0, 2] == data[table + 9] & 2


def test_missing_writer():
    """Use transitive order even when command IDs run backwards."""
    take = rule(3, [], effect(1, 44))
    drop = rule(2, [3], effect(44, 2))
    wait = rule(1, [2])
    place = rule(0, [1], effect(2, 5))
    boot = {(3, 4, 255): 1}
    intact = {"rules": [place, wait, drop, take]}
    assert not list(demands.detect(intact, boot))
    stripped = {"rules": [place, rule(1, [3]), take]}
    assert list(demands.detect(stripped, boot)) == [(effect(44, 2), 3, 0)]
    assert list(demands.detect({"rules": [rule(2, [], effect(44, 2))]}, boot)) == [
        (effect(1, 44), None, 2)
    ]


def test_masks():
    """Read overlapping composite flag masks one bit at a time."""
    first = rule(0, [], effect(0, 72, field=1, mask=72))
    second = rule(1, [0], effect(8, 128, field=1, mask=136))
    third = rule(2, [1], effect(0, 64, field=1, mask=64))
    boot = {(3, 1, bit): 0 for bit in (8, 64, 128)}
    assert list(demands.detect({"rules": [first, second, third]}, boot)) == [
        (effect(64, 0, field=1, mask=64), 0, 2)
    ]


def test_unordered():
    """Exclude a whole ambiguous field without suppressing independent demands."""
    rules = [
        rule(1, [], effect(2, 3)),
        rule(2, [], effect(3, 4), effect(8, 0, field=0, mask=8)),
        rule(3, [1, 2], effect(5, 6)),
    ]
    boot = {(3, 4, 255): 1, (3, 0, 8): 0}
    assert list(demands.detect({"rules": rules}, boot)) == [
        (effect(0, 8, field=0, mask=8), None, 2)
    ]


def test_no_travel():
    """Ignore actor movement and timed arrivals, including empty models."""
    move = rule(0, [], effect(2, 3, obj=44), effect(3, 4, obj=45))
    move["arrival"] = [45, 6]
    boot = {(44, 4, 255): 1, (45, 4, 255): 1}
    assert not list(demands.detect({"rules": [move]}, boot))
    assert not list(demands.detect({"rules": []}, boot))

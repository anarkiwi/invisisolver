"""Check route selection on competing paths, aliases and redirects."""

from tools import room_history, story_routes


def graph(*rows):
    """Build the directional subset of a lifted room map."""
    return {
        "edges": [
            {"object": a, "to": b, "directions": words.split(), "door": door}
            for a, b, words, door in rows
        ]
    }


def test_door_cost():
    """Take the longer walk only when door operations cost more commands."""
    net = story_routes.network(
        graph(
            (1, 2, "n", 8),
            (2, 5, "w", 9),
            (1, 3, "e", None),
            (3, 4, "e", None),
            (4, 5, "n", None),
        )
    )
    closed = {8, 9}
    assert list(story_routes.itinerary(net, 1, 5, closed.__contains__)) == [
        ("e", 3, None),
        ("e", 4, None),
        ("n", 5, None),
    ]
    assert list(story_routes.itinerary(net, 1, 2, closed.__contains__)) == [("n", 2, 8)]
    closed.clear()
    assert list(story_routes.itinerary(net, 1, 5, closed.__contains__)) == [
        ("n", 2, None),
        ("w", 5, None),
    ]


def test_binding():
    """Reject one command without losing another entrance to the same room."""
    world = graph((1, 2, "north n", None), (1, 2, "in", None), (1, 3, "in", None))
    world["edges"].append({"object": 1, "to": 4})
    assert room_history.itinerary(world, 1, 2, set()) == [("n", 2)]
    assert room_history.itinerary(world, 1, 2, {(1, "n", 2)}) == [("in", 2)]
    net = story_routes.network(world, resolve=min, prefer_last=True)
    assert list(net.edges) == [(1, 2)]
    assert list(story_routes.itinerary(net, 1, 2)) == [("in", 2, None)]

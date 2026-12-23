"""Check queue recognition independently of story-specific slots."""

from copy import deepcopy
from pathlib import Path

import pytest

from tools import clock_model, dispatch, world


@pytest.mark.parametrize(
    "game,expected,perform,context",
    [
        ("planetfall", 23662, 23312, (22596, 23260, {133: 7})),
        ("zork1", 22092, 22830, (22196, 22823, {})),
        ("suspended", 24712, 25954, (25210, 25901, {})),
    ],
)
def test_clock(game, expected, perform, context):
    """A competing grammar dispatch or an unrelated decrement is insufficient."""
    path = Path(f"target/{game}.z3")
    data = path.read_bytes()
    ir, _ = dispatch.expand(
        Path("target/release/invisisolver"),
        path,
        data,
        world.inventory(data),
        ["--handlers"],
    )
    functions = ir["functions"]
    assert clock_model.dispatcher(ir) == expected
    assert clock_model.clock_context(ir, perform) == context
    assert clock_model.clock_context(ir, expected) is None
    timer = functions[str(expected)]
    functions["0"] = deepcopy(timer)
    assert clock_model.dispatcher(ir) is None
    assert clock_model.clock_context(ir, perform) is None
    del functions["0"]
    for store in timer["effects"]:
        if store["op"] == "store_word":
            store["args"][1] = {"word": 0}
    assert clock_model.dispatcher(ir) is None

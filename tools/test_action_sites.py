"""Verify action roles, provenance and exact dominating guard predicates."""

import json
import subprocess

import pytest

from tools.action_sites import compile_sites


@pytest.mark.parametrize(
    "game,recipient,take_bit,open_bit",
    [
        ("zork1", "actor", 17, 11),
        ("planetfall", 52, 25, 11),
        ("suspended", "actor", 18, 8),
    ],
)
def test_handlers(game, recipient, take_bit, open_bit):
    """Recover transfer roles without relying on a fixed parser slot layout."""
    ir = json.loads(
        subprocess.check_output(
            ["target/release/invisisolver", f"target/{game}.z3", "--ir", "--handlers"]
        )
    )
    sites = compile_sites(ir)
    json.dumps(sites)
    roots = {
        t["template"]: form["routine"]
        for form in ir["grammar"]["forms"]
        for t in form["templates"]
    }
    take = next(
        e
        for e in sites[roots["get <direct>"]]
        if e["op"] == "move" and e["value"] == recipient
    )
    assert take["object"] == "direct"
    assert ["direct", take_bit, 1] in take["guards"]
    caller = ir["functions"][str(roots["get <direct>"])]
    assert any(
        e["pc"] == take["path"][0] and e["args"][0] == {"word": take["owner"] // 2}
        for e in caller["effects"]
        if e["op"] == "call"
    )
    assert any(
        e["op"] == "move" and e["object"] == "direct" and e["value"] == "room"
        for e in sites[roots["drop <direct>"]]
    )
    assert any(
        e["object"] == "direct"
        and e["value"] == "indirect"
        and ["indirect", open_bit, 1] in e["guards"]
        for e in sites[roots["put <direct> in <indirect>"]]
    )
    assert any(
        e["op"] == "set_attribute"
        and e["value"] == open_bit
        and ["direct", open_bit, 0] in e["guards"]
        for e in sites[roots["open <direct>"]]
    )


def test_path():
    """Include caller checks, retaining unsupported comparisons as provenance."""
    obj, dest = {"word": 5}, {"word": 9}
    caller = {
        "effects": [{"op": "call", "pc": 15, "args": [{"word": 25}]}],
        "guards": {"15": [[11, True], [12, False]]},
        "tests": {"11": {"value": {"ref": 1}}, "12": {"value": {"ref": 2}}},
        "defs": {
            "1": {"op": "inside", "args": [obj, dest]},
            "2": {"op": "inside", "args": [dest, obj]},
        },
    }
    helper = {
        "effects": [
            {"op": "clear_attribute", "pc": 60, "args": [obj, {"word": 1}]},
            {"op": "set_attribute", "pc": 61, "args": [obj, {"word": 32}]},
        ],
        "guards": {"60": [[51, True], [52, True], [53, True], [54, False]]},
        "tests": {str(50 + i): {"value": {"ref": i}} for i in range(1, 5)},
        "defs": {
            "0": {"op": "parent", "args": [dest]},
            "1": {"op": "eq_any", "args": [{"word": 8}, {"ref": 0}]},
            "2": {"op": "eq_any", "args": [{"ref": 0}, obj, dest]},
            "3": {"op": "zero", "args": [{"ref": 5}]},
            "4": {"op": "parent", "args": [{"word": 10}]},
            "5": {"op": "attribute", "args": [dest, {"word": 6}]},
        },
    }
    ir = {
        "functions": {"10": caller, "50": helper},
        "grammar": {"forms": [{"routine": 10, "templates": []}]},
    }
    (site,) = compile_sites(ir)[10]
    assert site["path"] == [15] and site["owner"] == 50
    assert site["guards"] == [
        [5, "parent", 9],
        [9, "parent", 8],
        [9, 6, 0],
        [10, "parent", 0],
    ]
    assert site["skipped_guards"] == [12, 52]


def test_conflicting_bindings():
    """A handler with competing transfer sources does not identify a direct slot."""
    ir = {
        "grammar": {
            "forms": [{"routine": 10, "templates": [{"template": "get <direct>"}]}]
        },
        "functions": {
            "10": {
                "effects": [
                    {
                        "op": "move",
                        "pc": 20 + i,
                        "args": [{"global": {"slot": i}}, {"word": 4}],
                    }
                    for i in (1, 2)
                ],
                "defs": {},
            }
        },
    }
    assert compile_sites(ir) == {10: []}

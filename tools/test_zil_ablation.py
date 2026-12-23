"""Check static solution coverage without downloading story data."""

import json

from tools.zil import PARSER
from tools.zil_ablation import ablate


def test_ablate(tmp_path):
    """Separate gains from aliases, source nouns and their interaction."""
    solution = tmp_path / "sample.solution"
    solution.write_text(
        """# demo
@actors
poet,get the blue lamp
get lantern
take lamp
take lamp
move lantern into box
get green lantern
get blue box
get
n
north
press ${reset:0:3}
@terminal done text
""",
        encoding="utf-8",
    )
    units = {"demo.zil": PARSER.parse("""
    <OBJECT LIGHT (SYNONYM LANTERN "NOT-A-NOUN") (ADJECTIVE BLUE)>
    <ROOM ROBOT (SYNONYM POET)>
    <ROUTINE UNUSED ()>
    """)}
    ir = {
        "objects": {"1": "blue lamp", "2": "box", "3": "Poet"},
        "grammar": {
            "verbs": {"1": ["get", "take"], "2": ["move"]},
            "directions": {"3": ["n", "north"]},
            "prepositions": {"4": ["in", "into"]},
            "forms": [
                {
                    "templates": [
                        {"verb": 1, "template": "get <direct>", "syntax": [1, 0, 0]},
                        {
                            "verb": 2,
                            "template": "move <direct> in <indirect>",
                            "syntax": [2, 0, 4],
                        },
                        {"verb": 2, "template": None, "syntax": [1, 99, 0]},
                    ]
                }
            ],
        },
    }
    result = json.loads(json.dumps(ablate(units, ir, solution)))
    assert (result["commands"], result["distinct"]) == (11, 10)
    arms = result["arms"]
    assert {k: v["matched"] for k, v in arms.items()} == {
        "canonical": 2,
        "aliases": 5,
        "vocabulary": 3,
        "both": 7,
    }
    assert arms["both"]["without_parser"]["misses"] == {
        "get green lantern": 1,
        "press ${reset:0:3}": 1,
    }
    assert arms["both"]["misses"] == {
        "get green lantern": 1,
        "get blue box": 1,
        "get": 1,
        "press ${reset:0:3}": 1,
    }


def test_unresolved_inputs(tmp_path):
    """Keep compound and capture-dependent lines in the denominator."""
    solution = tmp_path / "input.solution"
    solution.write_text(
        "open lamp and box\nopen ${reset}\nunknown,open box\nopen box now\nopen box\n",
        encoding="utf-8",
    )
    ir = {
        "objects": {"1": "lamp and box", "2": "${reset}"},
        "grammar": {
            "directions": {},
            "verbs": {"1": ["open"]},
            "forms": [
                {
                    "templates": [
                        {"verb": 1, "syntax": [1, 0, 0], "template": "open <direct>"}
                    ]
                }
            ],
        },
    }
    result = ablate({}, ir, solution)
    assert result["commands"] == 5
    for arm in result["arms"].values():
        assert arm["distinct"] == 1
        assert "open box" not in arm["misses"]

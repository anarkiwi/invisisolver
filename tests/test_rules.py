"""Tests of rule extraction and pricing on the story of the cone tests."""

# pylint: disable=missing-function-docstring,wrong-import-order,ungrouped-imports

import json
import sys
from math import inf

import pytest

from conftest import story
from invisisolver import rules as module
from invisisolver.rules import Literal, Rules, describe, mentions, render, show
from invisisolver.zil import Program, read


def K(*values):  # pylint: disable=invalid-name
    return ("K", frozenset(values))


def build(extra=""):
    return Rules(Program(read(story(extra))))


@pytest.fixture(name="found", scope="module")
def _found():
    return build()


def rule(found, routine, kind):
    matches = [i for i, r in enumerate(found.rules) if (r.routine, r.effect[0]) == (routine, kind)]
    assert matches
    return matches[0]


def test_show_round_trips_compact_zil():
    text = '<COND (<FSET? ,LAMP A3> <SET L0 .L1> <PRINTI "x">)>'
    assert show(read(text)[0]) == text


def test_mentions_looks_inside_literals_and_terms():
    literal = Literal(("ANY", (Literal(("EQ", ("G", 3), K(5)), True),)), True)
    assert mentions(literal, frozenset((("G", 3),)))
    assert not mentions(literal, frozenset((("G", 4),)))


def test_object_parents_and_flags_are_read():
    lamp = Program(read(story())).objects["LAMP"]
    assert (lamp.parent, lamp.flags) == ("ROOM", frozenset((3,)))


def test_guards_include_earlier_clauses_that_leave(found):
    win = found.rules[rule(found, "R1020", "END")]
    assert win.conditions == (Literal(("IN", K(2), K(3)), True),)
    assert win.text == "You win."
    write = found.rules[rule(found, "R1020", "W")]
    assert write.conditions == (Literal(("IN", K(2), K(3)), False),)
    move = found.rules[rule(found, "R1010", "L")]
    assert move.effect == ("L", K(0, 2), K(3))
    assert move.conditions == (
        Literal(("EQ", ("G", 3), K(5)), True),
        Literal(("A", K(0, 2), K(3)), True),
    )


def test_start_and_action_meet_literals_for_free(found):
    move = found.rules[rule(found, "R1010", "L")]
    assert found.chosen(move.conditions[0]) and not found.holds(move.conditions[0])
    assert found.holds(move.conditions[1]) and not found.chosen(move.conditions[1])
    assert found.needs(move.conditions) == []
    assert found.cost[rule(found, "R1010", "L")] == 1
    assert found.holds(Literal(("CMP", "G?", ("G", 2), K(3)), False))
    assert found.holds(Literal(("CMP", "L?", K(0xFFFF), K(0)), True))
    assert not found.holds(Literal(("T", ("X", "opaque")), True))


def test_endings_cost_their_cheapest_achievers(found):
    win = rule(found, "R1020", "END")
    clock = rule(found, "GO", "END")
    assert found.cost[win] == 2 and found.cost[clock] == 2
    plan = found.plan(win)
    assert plan["steps"][0]["needs"] == "(IN {2} {3})"
    assert plan["steps"][0]["by"]["rule"] == "(L {0,2} {3})"
    assert plan["steps"][0]["by"]["action"] == ["(EQ G3 {5})"]
    lines = list(render(plan))
    assert lines[0].startswith("(END QUIT) in R1020 [cost 2]")
    assert lines[2].endswith("when (EQ G3 {5})")


def test_callers_add_their_conditions():
    extra = "<COND (<AND <NOT <ZERO? ,G8>> <FSET? ,DOOR A6>> <R1030>)>"
    helper = "<ROUTINE R1030 () <FSET ,LAMP A7> <RTRUE>>"
    found = Rules(Program(read(story(extra) + helper)))
    index = rule(found, "R1030", "A")
    assert found.site("R1030")[0] == "R1020"
    assert found.site("R1020") is None
    assert found.entry["R1030"] == 2
    assert found.cost[index] == 3
    plan = found.plan(index)
    assert plan["routine"] == "R1030 < R1020"
    assert [step["needs"] for step in plan["steps"]] == [
        "(T G8)",
        "(A {3} {6})",
    ]


def test_achievers_match_value_and_polarity(found):
    assert found.achieves(("G", 8, frozenset((0, 4))), Literal(("T", ("G", 8)), True))
    assert not found.achieves(("G", 8, frozenset((0,))), Literal(("T", ("G", 8)), True))
    assert found.achieves(("G", 8, frozenset((0,))), Literal(("T", ("G", 8)), False))
    assert found.achieves(("G", 8, frozenset((4,))), Literal(("EQ", ("G", 8), K(4, 5)), True))
    assert not found.achieves(("G", 8, frozenset((4,))), Literal(("EQ", ("G", 8), K(4)), False))
    assert not found.achieves(("G", 9, None), Literal(("T", ("G", 8)), True))
    assert found.achieves(("G", 8, None), Literal(("CMP", "G?", ("G", 8), K(3)), True))
    assert found.achieves(("A", K(2), K(3), False), Literal(("A", K(2, 4), K(3)), False))
    assert not found.achieves(("A", K(2), K(3), False), Literal(("A", K(2), K(3)), True))
    assert not found.achieves(("L", K(2), K(3)), Literal(("IN", K(2), K(3)), False))
    assert found.achieves(("L", K(2), K(0)), Literal(("IN", K(2), K(3)), False))
    assert not found.achieves(("L", K(1), K(3)), Literal(("IN", K(2), K(3)), True))


def test_disjunctions_cost_their_cheapest_part():
    extra = "<COND (<OR <FSET? ,DOOR A6> <IN? ,LAMP ,DOOR>> <SETG G9 1>)>"
    found = build(extra)
    index = [i for i, r in enumerate(found.rules) if r.effect[:2] == ("G", 9)][0]
    (literal,) = found.rules[index].conditions[1:]
    assert literal.atom[0] == "ANY" and len(literal.atom[1]) == 2
    assert found.price(literal) == 1
    assert found.cost[index] == 2


def test_summary_counts_and_orders_endings(found):
    summary = found.summary()
    assert summary["rules"]["END"] == 2
    assert summary["unreachable"] == sum(cost == inf for cost in found.cost) == 0
    assert {ending["text"] for ending in summary["endings"]} == {"Out of time.", "You win."}
    assert sum(summary["unmet_conditions"].values()) == len(found.rules)


def test_describe_names_unknown_values():
    assert describe(("G", 4, None)) == "G4 any"
    assert describe(Literal(("T", ("X", "<LOC ,G1>")), False)) == "not (T <LOC ,G1>)"


def test_command_prints_plans(tmp_path, monkeypatch, capsys):
    source, output = tmp_path / "story.zil", tmp_path / "rules.json"
    source.write_text(story(), encoding="utf8")
    monkeypatch.setattr(sys, "argv", ["invisisolver-rules", str(source), str(output)])
    module.main()
    assert len(json.loads(output.read_text(encoding="utf8"))["endings"]) == 2
    assert "== You win." in capsys.readouterr().out

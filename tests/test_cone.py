"""Tests of the ZIL reader and the cone analysis on a small story written for them."""

# pylint: disable=missing-function-docstring

import json
import sys

import pytest

from invisisolver import cone as module
from invisisolver.cone import DISP, IN, RND, TOP, Cone, combine, instantiate, join, overlap
from invisisolver.zil import Atom, Form, Program, numbered, read

GLOBALS, TABLE, STATIC = 128, 608, 616


def story(extra=""):
    """A version 3 story with a clock ending, a dispatcher and two action routines."""
    image = bytearray(624)
    image[10:16] = bytes((0, 64, 0, GLOBALS, STATIC >> 8, STATIC & 255))
    image[618:620] = bytes((0x12, 0x34))
    data = " ".join(str(byte) for byte in image)
    return f"""
<VERSION 3>
<CONSTANT DATA-0 <TABLE (BYTE) {data}>> ;"@0"
<OBJECT ROOM (DESC "room") (P1 R1010)>
<OBJECT LAMP (IN ROOM) (FLAGS A3) (P2 0 7)>
<OBJECT DOOR (P1 R1020)>
<ROUTINE GO ()
  <SETG G0 2>
  <REPEAT ()
    <READ {TABLE} {TABLE + 4}>
    <SETG G1 <GETB {TABLE} 1>>
    <R1000 ,G1 ,LAMP>
    <COND (<G? ,G2 3> <PRINTI "Out of time."> <QUIT>)>
    <INC G2>
  >
>
<ROUTINE R1000 ((L0 0) (L1 0) (L2 0))
  <SETG G3 .L0>
  <SET L2 <APPLY <GETP ,ROOM P1> .L1>>
  <COND (<ZERO? .L2> <SET L2 <APPLY <GETP ,DOOR P1>>>)>
  <RETURN .L2>
>
<ROUTINE R1010 ((L0 0))
  <COND (<AND <EQUAL? ,G3 5> <FSET? .L0 A3>>
    <FCLEAR .L0 A3>
    <SETG G4 <GETP .L0 P2>>
    <MOVE .L0 ,DOOR>
    <RTRUE>
  )>
  <RFALSE>
>
<ROUTINE R1020 ()
  <COND (<IN? ,LAMP ,DOOR> <PRINTI "You win."> <QUIT>)>
  <PUT {TABLE + 4} 0 <+ <GET {TABLE + 4} 0> <RANDOM 3>>>
  <SETG G5 <GET {STATIC} 1>>
  <SET-VAR 22 9>
  <SETG G7 <VALUE 22>>
  {extra}
  <RFALSE>
>
"""


@pytest.fixture(name="program", scope="module")
def _program():
    return Program(read(story()))


def ending(analysis, text):
    """The cone of the ending that follows the given printed text."""
    nodes = [node for node, _, printed in analysis.sinks.values() if printed == text]
    assert len(nodes) == 1
    return analysis.cone(nodes)


def test_reader_keeps_structure_and_skips_placement_comments():
    forms = read('<A (B 1 -2) ,C .D "say \\"hi\\""> ;"@12" <E>')
    assert [form.head for form in forms] == ["A", "E"]
    assert forms[0][1] == (Atom("B"), 1, -2)
    assert forms[0][2].name == "C" and forms[0][3].name == "D"
    assert isinstance(forms[0], Form) and str(forms[0][4]) == 'say \\"hi\\"'


def test_numbered_needs_the_letter_and_digits():
    assert numbered(Atom("G12"), "G") == 12
    assert numbered(Atom("GO"), "G") is None
    assert numbered(Atom("L3"), "G") is None
    assert numbered(7, "G") is None


def test_program_reads_header_objects_and_routine_addresses(program):
    assert (program.globals, program.static, program.defaults) == (GLOBALS, STATIC, 64)
    assert program.objects["LAMP"].number == 2
    assert program.objects["ROOM"].properties[1] == (505).to_bytes(2, "big")
    assert program.packed == {500: "R1000", 505: "R1010", 510: "R1020"}
    assert program.word(618) == 0x1234 and program.word(700) is None
    assert program.default(2) == 0
    assert program.routines["R1000"].defaults == [0, 0, 0]


def test_value_sets_join_and_combine():
    assert join(frozenset((1,)), frozenset((2,))) == {1, 2}
    assert join(TOP, frozenset((2,))) is TOP
    assert join(frozenset(range(40)), frozenset(range(40, 80))) is TOP
    assert combine("+", frozenset((1, 2)), frozenset((10,))) == {11, 12}
    assert combine("-", frozenset((1,)), frozenset((2,))) == {0xFFFF}
    assert combine("/", frozenset((1,)), frozenset((0,))) is TOP
    assert combine("+", TOP, frozenset((600,))) == {("ptr", 600)}
    assert combine("+", frozenset((("pp", 1, 2),)), frozenset((2,))) == {("pp", 1, 2)}
    assert combine("*", frozenset((("pp", 1, 2),)), frozenset((2,))) is TOP


def test_overlap_treats_unknown_parts_as_any_and_tables_as_intervals():
    assert overlap(("A", 2, 3), ("A", None, 3))
    assert not overlap(("A", 2, 3), ("A", 2, 4))
    assert not overlap(("A", 2, 3), ("L", 2))
    assert overlap(("M", 608, 610), ("M", 609, 616))
    assert not overlap(("M", 608, 610), ("M", 610, 612))


def test_instantiate_replaces_only_the_named_routine_placeholders():
    deps = frozenset((("par", "R1", 0), ("par", "R1", 4), ("ctx", "R1"), ("par", "R2", 0)))
    found = instantiate(deps, "R1", [frozenset((("G", 1),))], frozenset((("G", 2),)))
    assert found == {("G", 1), ("G", 2), ("par", "R2", 0)}


def test_player_choice_separates_the_endings(program):
    analysis = Cone(program).run()
    assert analysis.inputs == {3}
    assert set(analysis.roots) == {"GO", "R1010", "R1020"}
    assert ending(analysis, "Out of time.") == {("G", 2)}
    assert ending(analysis, "You win.") == {("L", 2), ("A", 2, 3)}
    assert DISP in analysis.graph[("w", ("L", 2))]


def test_values_come_from_static_data_and_computed_variables(program):
    analysis = Cone(program).run()
    assert analysis.globals[4] == {0, 7}
    assert analysis.globals[5] == {0, 0x1234}
    assert analysis.globals[6] == {0, 9}
    assert analysis.globals[7] == {0, 9}
    assert analysis.written == set()


def test_following_computed_calls_joins_the_clock_and_input_to_the_win(program):
    analysis = Cone(program, sound=True).run()
    assert analysis.roots == ["GO"]
    won = ending(analysis, "You win.")
    assert {("G", 2), ("G", 3), ("G", 1), ("L", 2), ("A", 2, 3)} <= won
    assert ("M", TABLE + 1, TABLE + 2) in won
    assert IN in analysis.graph[("w", ("M", TABLE, STATIC))]
    assert RND in analysis.graph[("w", ("M", TABLE + 4, TABLE + 6))]


def test_influence_links_a_location_to_what_its_writers_read(program):
    analysis = Cone(program).run()
    graph = analysis.influence(analysis.cone())
    assert graph.has_edge(("L", 2), ("A", 2, 3))
    assert graph.has_edge(("G", 2), ("G", 2))
    assert not graph.has_edge(("G", 2), ("L", 2))


def test_written_properties_are_not_read_from_their_declarations():
    program = Program(read(story("<PUTP ,LAMP P2 4>")))
    analysis = Cone(program).run()
    assert analysis.written == {2}
    assert analysis.globals[4] is TOP
    assert ("P", 2, 2) in analysis.graph[("w", ("G", 4))]
    assert ("P", 2, 2) not in analysis.cone()


def test_property_tables_and_unknown_operands():
    extra = """<SETG G8 <GETB <GETPT ,LAMP P2> 1>>
  <FSET <FIRST? ,ROOM> A5>
  <COND (<FSET? <FIRST? ,ROOM> A5> <RESTART>)>"""
    analysis = Cone(Program(read(story(extra)))).run()
    assert analysis.globals[8] == {0, 7}
    assert ("w", ("A", None, 5)) in analysis.graph
    restart = [node for node, kind, _ in analysis.sinks.values() if kind == "RESTART"]
    assert {("L", None), ("A", None, 5)} <= analysis.cone(restart)


def test_unknown_form_is_refused(program):
    broken = Program(read(story("<FROB 1>")))
    with pytest.raises(NotImplementedError, match="FROB in R1020"):
        Cone(broken).run()
    assert "FROB" not in module.HANDLERS and program.version == 3


def test_command_writes_summary(tmp_path, monkeypatch, capsys):
    source, output = tmp_path / "story.zil", tmp_path / "cone.json"
    source.write_text(story(), encoding="utf8")
    monkeypatch.setattr(sys, "argv", ["invisisolver-cone", str(source), str(output)])
    module.main()
    summary = json.loads(output.read_text(encoding="utf8"))
    assert summary["routines"] == {"declared": 4, "reached": 4}
    assert summary["inputs"] == [3]
    assert [ending["text"] for ending in summary["endings"]] == ["Out of time.", "You win."]
    assert summary["components"]["largest"][0] == 1
    assert "cone_nodes" not in json.loads(capsys.readouterr().out)

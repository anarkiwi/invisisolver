"""The premise is measured on made tables, on made p-code and on Zork I."""

import json
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

from tools import premise, survey

PCODE = """module attributes {z.bytes = dense<"0x03"> : tensor<1xi8>, z.version = 3 : i32} {
  func.func @start() -> i16 attributes {z.basis = "decoded"} {
    z.stop
  }
  func.func @r90(%arg0: i16, %arg1: i16) -> i16 attributes {z.address = 144 : i32} {
    %0 = z.dispatch %arg1() [] {z.assumes = ["REFERRED"]}
    return %0 : i16
  }
  func.func @r98(%arg0: i16) -> i16 attributes {z.address = 152 : i32} {
    %c7 = arith.constant 7 : i16
    %0 = call @r90(%c7, %arg0) : (i16, i16) -> i16
    return %0 : i16
  }
  func.func @r100(%arg0: i16, %arg1: i16) -> i16 attributes {z.address = 256 : i32} {
    z.set 30, %arg0 {z.globals = [unit, #z.numbers<1>]}
    z.set 31, %arg0
    %0 = z.get 40
    %c9 = arith.constant 9 : i16
    %1 = z.prop %0[%c9] {z.in = [unit, #z.numbers<9>]}
    %2 = z.dispatch %1() []
    %3 = z.parent %0
    %c8 = arith.constant 8 : i16
    %4 = z.prop %3[%c8]
    %5 = z.dispatch %4() []
    %6 = z.get 21
    %7 = z.loadw %6[%arg0]
    %8 = call @r98(%7) : (i16) -> i16
    %c300 = arith.constant 300 : i16
    %9 = z.loadw %c300[%arg0]
    %10 = z.dispatch %9() []
    %11 = z.get 23
    %12 = z.get 50
    %13 = z.loadw %11[%12]
    %14 = z.dispatch %13() []
    %c255 = arith.constant 255 : i16
    %15 = arith.subi %c255, %arg1 : i16
    %16 = z.get 22
    %17 = z.loadw %16[%15]
    return %10 : i16
  }
  func.func @r200(%arg0: i16) -> i16 attributes {z.address = 512 : i32} {
    %0 = z.get 30
    %c5 = arith.constant 5 : i16
    %c6 = arith.constant 6 : i16
    %c0 = arith.constant 0 : i16
    %1 = arith.cmpi eq, %0, %c5 : i16
    %2 = arith.cmpi eq, %0, %c6 : i16
    %3 = arith.ori %1, %2 : i1
    cf.cond_br %3, ^bb1, ^bb2
  ^bb1:  // pred: ^bb0
    %4 = z.get 40
    %5 = z.attr %4[%c5]
    cf.cond_br %5, ^bb2, ^bb3(%4 : i16)
  ^bb2:  // 2 preds: ^bb0, ^bb1
    %6 = z.get 40
    %7 = z.parent %6
    %8 = arith.cmpi eq, %7, %c5 : i16
    cf.cond_br %8, ^bb3(%6 : i16), ^bb4
  ^bb3(%9: i16):  // 2 preds: ^bb1, ^bb2
    %10 = z.get 41
    %11 = arith.cmpi eq, %10, %c0 : i16
    cf.cond_br %11, ^bb4, ^bb5
  ^bb4:  // 2 preds: ^bb2, ^bb3
    %12 = arith.cmpi eq, %10, %c5 : i16
    cf.cond_br %12, ^bb5, ^bb6
  ^bb5:  // 2 preds: ^bb3, ^bb4
    %13 = arith.cmpi eq, %arg0, %c5 : i16
    cf.cond_br %13, ^bb6, ^bb7
  ^bb6:  // 2 preds: ^bb4, ^bb5
    %14 = call @r90(%c5, %c6) : (i16, i16) -> i16
    %15 = arith.cmpi eq, %14, %c0 : i16
    cf.cond_br %15, ^bb7, ^bb8
  ^bb7:  // 2 preds: ^bb5, ^bb6
    %16 = z.random %c5
    %17 = arith.cmpi sgt, %16, %c5 : i16
    cf.cond_br %17, ^bb8, ^bb9
  ^bb8:  // 2 preds: ^bb6, ^bb7
    %18 = arith.cmpi eq, %9, %c0 : i16
    %19 = arith.ori %18, %13 : i1
    cf.cond_br %19, ^bb9, ^bb3(%9 : i16)
  ^bb9:  // 2 preds: ^bb7, ^bb8
    cf.cond_br %5, ^bb10, ^bb10
  ^bb10:  // 2 preds: ^bb9, ^bb9
    %20 = arith.cmpi eq, %0, %c5 {z.never} : i16
    cf.cond_br %20, ^bb1, ^bb11 {z.never}
  ^bb11:  // pred: ^bb10
    %21 = z.scan %0, %c5, %c6, %c5
    %22 = arith.cmpi ne, %21, %c0 : i16
    cf.cond_br %22, ^bb12, ^bb13
  ^bb12:  // pred: ^bb11
    return %c0 : i16
  ^bb13:  // pred: ^bb11
    return %c5 : i16
  }
}"""
INFODUMP = """#!/bin/sh
cat <<'END'
  Verb entries = 2

255. 1 entry, verb = "a"
    [00 00 00 00 00 00 00 01] "a"
  1. @ $0384, verb = "b"
    [ffff ffff 0398 0000] "b"
    [0004 0000 000f] "b OBJ"

  Action table entries = 3

action# pre-action-routine action-routine

  0.     0   100  "a"
  1.   100   100  "a OBJ"
  2.     0    64  "b"
END
"""


def put(memory, at, *words):
    """Write big-endian words into memory."""
    for n, value in enumerate(words):
        memory[at + 2 * n : at + 2 * n + 2] = value >> 8, value & 255


def made():
    """A story of version 3 with two rooms, a door, a grammar and tables of actions."""
    memory = np.zeros(2048, np.uint8)
    memory[0] = 3
    put(memory, 64 - 32 + 2 * 21, 306, 600)
    put(memory, 300, 128, 128, 50, 0, 128, 0)
    put(memory, 600, 700, 710)
    memory[700], memory[708] = 1, 2
    memory[710], memory[718], memory[726] = 2, 0, 1
    put(memory, 998, 0x8000, 0x1234, 0x8000)

    def room(number, parent, *held):
        properties = [{"id": i, "data": list(data)} for i, data in held]
        return {"id": number, "parent": parent, "attributes": [7, number]} | {
            "properties": properties
        }

    objects = [
        room(1, 0),
        room(2, 1, (31, [3]), (30, [1, 244]), (29, [0, 128, 0]), (9, [1, 0])),
        room(3, 1, (31, [2, 30, 1, 244]), (30, [2, 4, 0, 0, 0]), (29, [9] * 6)),
        room(4, 2, (31, [2]), (28, [2, 5, 0, 0, 0])),
        room(5, 2, (9, [0, 0])),
    ]
    flags = [[19, 31, 0], [50, 200, 30], [19, 29, 0], [19, 28, 0]]
    flags += [[65, 255, 0], [65, 254, 0], [128, 1, 0]]
    info = {"version": 3, "objects": objects, "map": {"globals": 64, "static": 600}}
    info["dictionary"] = [{"data": data} for data in flags]
    loop = [{"pc": 257, "successors": [260, 263]}, {"pc": 260, "successors": [263]}]
    loop += [{"pc": 263, "successors": [260]}]
    code = {"routines": [{"address": 256, "entry": 257, "code": loop}]}
    return premise.Story(3, memory, info, code, {256, 512}, {1000: "text"})


def test_dictionaries_name_directions_and_verbs():
    """Each format gives its directions and verbs, and a dictionary of neither gives none."""
    found = premise.vocabulary(made().info["dictionary"])
    assert found["format"] == "classic"
    assert sorted(found["directions"].tolist()) == [28, 29, 30, 31]
    assert found["verbs"].tolist() == [255, 254]
    words = [[63, 0, 8], [62, 0, 10], [3, 132, 1], [0, 0, 2], [0, 0, 136]]
    found = premise.vocabulary([{"data": data} for data in words])
    assert found["format"] == "classed"
    assert (found["directions"].tolist(), found["verbs"].tolist()) == ([63, 62], [900])
    found = premise.vocabulary([{"data": data} for data in words + [[5, 0, 16]]])
    assert found["format"] is None and found["verbs"].size == 0
    assert premise.vocabulary([{"data": [1]}, {"data": [2]}])["format"] is None
    assert premise.vocabulary([])["format"] is None


def test_exits_are_read_by_the_forms_that_say_most():
    """Every exit of a room has a form, or is listed, and other objects are apart."""
    found = premise.exits(made())
    forms = {(f["length"], f["form"]): f for f in found["forms"]}
    assert (found["rooms"], found["exits"], found["parents"]) == (2, 6, {1: 2, 2: 1})
    assert found["elsewhere"] == [[4, 2, 31, "02"], [4, 2, 28, "0205000000"]]
    assert set(forms) == {(1, "room"), (2, "string"), (3, "routine zero")} | {
        (4, "room global string"),
        (5, "room object zero zero zero"),
        (6, None),
    }
    door = forms[5, "room object zero zero zero"]["fields"][1]
    assert door == {"kinds": ["object"], "distinct": 1, "shared": [4, 7]}
    assert forms[2, "string"]["fields"][0]["spans"] == {"text": 1}
    assert forms[6, None]["odd"] == [[3, 29, "090909090909"]]
    assert forms[4, "room global string"]["fields"][1]["kinds"] == ["global"]


def test_the_form_that_says_most_is_taken_first():
    """A form of few values beats one that reads more data but says little of each."""
    ways = {1: {("a",), ("b",)}, 2: {("b",)}, 3: {("a",), ("b",)}, 4: set()}
    saved = {("a",): 8.0, ("b",): 1.0}.get
    assert premise.cover(ways, saved) == [(("a",), [1, 3]), (("b",), [2]), (None, [4])]
    kinds = {"zero": (1, {0}), "low": (1, range(4)), "pair": (2, {1})}
    assert set(premise.tilings(b"\0\1", kinds)) == {
        ("zero", "low"),
        ("low", "low"),
        ("pair",),
    }


def test_strings_start_after_the_end_of_another():
    """A string can start at a packed address that follows a word with the end bit."""
    memory = made().memory
    spans = [{"kind": "text", "address": 998, "length": 6}]
    spans += [{"kind": "table", "address": 0, "length": 64}]
    assert premise.texts(memory, spans) == {998: "text", 1000: "text"}
    memory[0] = 5
    assert premise.texts(memory, spans) == {1000: "text"}
    assert premise.unpacked(memory, 250, 0x2A) == 1000
    memory[0], memory[0x2A + 1] = 6, 2
    assert premise.unpacked(memory, 246, 0x2A) == 1000
    assert premise.packed(memory, {1000, 1001}, 0x2A) == {246}


def test_the_dispatcher_names_the_verb_and_the_tables():
    """Calls through tables and properties, also by other routines, find the dispatcher."""
    tale = made()
    found = premise.chains(tale, premise.parse(PCODE))
    assert found["dispatchers"] == [
        {"routine": 256, "verb": [30, 31], "tables": [306, 300], "properties": {9: 1}}
    ]
    assert found["verb_tables"] == [600]
    assert (found["values"], found["routines"], found["strays"]) == (1, 1, [])
    assert found["tests"] == dict.fromkeys(premise.TESTS, 1) | {"other": 2, "verb": 2}
    assert found["other"] == {"cmpi(constant,random)": 1, "mixed": 1}


def test_p_code_is_parsed_into_values_tests_and_edges():
    """Dead branches and branches to one block are no tests, and every edge is kept."""
    funcs = {func.name: func for func in premise.parse(PCODE)}
    last = funcs["@r200"]
    assert funcs["@start"].address is None and last.arguments == ["%arg0"]
    assert len(last.tests) == 10 and len(last.edges) == 24
    assert last.defs["%9"].name == "merge" and premise.number(last, "%c6") == 6
    assert premise.held(last, "%10") == 41 and premise.held(last, "%c6") is None
    assert not premise.irreducible("^bb0", funcs["@r100"].edges)


def test_grammar_is_read_in_the_format_that_fills_its_table():
    """Lines of fixed and of varying size are told apart by where those of each verb end."""
    tale = made()
    known = {"verbs": 2, "actions": 3, "lines": 3}
    known |= {"routines": [256, 256, 100], "pre": [0, 256, 0]}
    found, _ = premise.dispatcher(premise.parse(PCODE), lambda g: [306, 600, 0][g - 21])
    row = premise.grammar(tale, found, [600], known)
    assert (row["format"], row["gap"], row["actions"]) == ("fixed", [1], [2, 0, 1])
    assert (row["verbs"], row["missing"], row["entries"]) == (2, [], 3)
    assert (row["valid"], row["empty"], row["bad"]) == ([2, 1], [0, 2], [[2, 100]])
    assert row["agree"] == [True, True] and (row["routines"], row["pre"]) == (2, 1)
    memory = tale.memory
    put(memory, 600, 800, 807)
    memory[800:815] = [2, 0, 5, 0x40, 6, 0, 0, 1, 0x80, 7, 0, 0, 0, 0, 0]
    verbs = np.array([255, 254])
    assert premise.syntaxes(tale, verbs, 600) == {
        "format": "compact",
        "gap": [0],
        "actions": [5, 6, 7],
    }
    memory[808] = 0xC0
    assert premise.syntaxes(tale, verbs, 600)["format"] is None


def test_syntaxes_that_words_point_to_are_read():
    """A verb gives its action and its lines with one and two objects, or is listed."""
    tale = made()
    put(tale.memory, 900, 3, 0, 920, 0, 65535, 0, 0, 930, 1, 0, 0, 0)
    put(tale.memory, 960, 0, 0, 2040, 0)
    put(tale.memory, 920, 1, 4)
    put(tale.memory, 930, 2, 5, 0, 0, 0, 0, 6)
    put(tale.memory, 2040, 500)
    assert premise.pointed(tale, np.array([900, 908, 960, 900, 1000]), 970) == {
        "format": "pointed",
        "actions": [3, 4, 5, 6],
        "unread": [960, 1000],
    }
    words = [{"data": data} for data in ([63, 0, 8], [3, 132, 1], [3, 140, 1])]
    tale.info["dictionary"] = words
    row = premise.grammar(tale, [], [], {"verbs": 2})
    assert (row["dictionary"], row["verbs"], row["actions"]) == (
        "classed",
        2,
        [3, 4, 5, 6],
    )
    assert "entries" not in row


def test_flow_with_two_ways_into_a_cycle_is_not_reducible():
    """A loop with one entry is reducible, and one that is entered at two places is not."""
    assert premise.irreducible(0, [(0, 1), (1, 2), (2, 1), (2, 3)]) is False
    assert premise.irreducible(0, [(0, 1), (0, 2), (1, 3), (2, 3)]) is None
    assert premise.irreducible(0, [(0, 1), (1, 1), (1, 2), (2, 0), (9, 0)]) is False
    assert premise.irreducible(0, [(0, 1), (0, 2), (1, 2), (2, 1)])
    found = premise.flow(made(), premise.parse(PCODE))
    assert (found["routines"], found["cyclic"], found["irreducible"]) == (1, 1, [256])
    assert (found["lifted"], found["lifted_irreducible"]) == (5, [512])
    assert found["lifted_cyclic"] == 1


def tools(tmp_path):
    """Commands that stand for infodump, dezorkify and docker, and what docker was given."""
    made_ = {"infodump": INFODUMP, "dezorkify": "#!/bin/sh\necho lifted\n"}
    made_["docker"] = f'#!/bin/sh\necho "$@" > {tmp_path}/given\ncat\necho promoted\n'
    for name, text in made_.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
        (tmp_path / name).chmod(0o755)
    return {name: str(tmp_path / name) for name in made_}


def test_infodump_is_read(tmp_path):
    """Counts and routines come from the text of infodump, without lines of no action."""
    found = premise.reference("story", tools(tmp_path)["infodump"])
    assert (found["verbs"], found["actions"], found["lines"]) == (2, 3, 2)
    assert (found["routines"], found["pre"]) == ([256, 256, 100], [0, 256, 0])


def test_stories_are_measured_into_files(tmp_path, monkeypatch, capsys):
    """Every story gets a file once, from kept p-code or from the image, and a report."""
    paths = tools(tmp_path)
    monkeypatch.setenv("PATH", str(tmp_path), prepend=":")
    monkeypatch.setattr(premise, "story", lambda name: "target/counter.z3")
    (tmp_path / "kept.mlir").write_text(PCODE, encoding="utf-8")
    line = ["premise.py", str(tmp_path / "out"), "kept", "new"]
    line += [f"--facts={tmp_path}", f"--infodump={paths['infodump']}"]
    monkeypatch.setattr(sys, "argv", line + [f"--dezorkify={paths['dezorkify']}"])
    premise.main()
    given = (tmp_path / "given").read_text(encoding="utf-8")
    assert given.strip() == (
        f"run -i --rm --ulimit core=0 {premise.IMAGE} "
        "irbridge run --major 22 --plugin-env Z_PLUGIN -- "
        f"mlir-opt --pass-pipeline={survey.PIPELINE}"
    )
    rows = {p.stem: json.loads(p.read_text()) for p in (tmp_path / "out").glob("*")}
    assert rows["kept"]["flow"]["lifted"] == 5 and rows["new"]["flow"]["lifted"] == 0
    assert rows["kept"]["flow"]["routines"] > 0 and rows["kept"]["version"] == 3
    assert rows["kept"]["grammar"]["reference"]["verbs"] == 2
    (tmp_path / "out" / "kept.json").write_text("{}", encoding="utf-8")
    premise.main()
    assert (tmp_path / "out" / "kept.json").read_text(encoding="utf-8") == "{}"
    (tmp_path / "out" / "kept.json").write_text(json.dumps(rows["kept"]))
    monkeypatch.setattr(sys, "argv", line[:2] + ["--report"])
    premise.main()
    tables = capsys.readouterr().out.split("\n\n")
    assert [t.count("| kept |") + t.count("| new |") for t in tables] == [2] * 4


def image():
    """Whether the image of the analysis and infodump are here."""
    if not all(map(shutil.which, ("docker", "dezorkify", "infodump"))):
        return False
    asked = ["docker", "image", "inspect", premise.IMAGE]
    return not subprocess.run(asked, capture_output=True, check=False).returncode


@pytest.mark.skipif(not image(), reason="needs dezorkify, its image and infodump")
def test_zork_fits_the_premise(tmp_path, monkeypatch):
    """Zork I has typed exits, one dispatcher, a grammar that infodump agrees with."""
    line = ["premise.py", str(tmp_path), "zork1", f"--image={premise.IMAGE}"]
    monkeypatch.setattr(sys, "argv", line)
    premise.main()
    row = json.loads((tmp_path / "zork1.json").read_text(encoding="utf-8"))
    found, words, flow = row["exits"], row["grammar"], row["flow"]
    assert (found["dictionary"], found["rooms"], found["exits"]) == (
        "classic",
        110,
        352,
    )
    assert {f["length"] for f in found["forms"]} == {1, 2, 3, 4, 5}
    assert all(f["form"] for f in found["forms"])
    assert [d["verb"] for d in row["chains"]["dispatchers"]] == [[102]]
    assert row["chains"]["routines"] == row["chains"]["values"] == 117
    assert row["chains"]["tests"]["verb"] > row["chains"]["tests"]["other"] > 0
    assert (words["format"], words["verbs"], len(words["actions"])) == (
        "fixed",
        135,
        267,
    )
    assert words["reference"]["lines"] == 267 and words["agree"] == [True, True]
    assert words["valid"][0] == words["entries"] == words["reference"]["actions"]
    assert words["verb_tables"] == [words["static"]]
    assert flow["irreducible"] == flow["lifted_irreducible"] == []
    assert flow["routines"] == flow["lifted"] > flow["cyclic"] > 50
    assert Path(tmp_path / "zork1.json").stat().st_size > 1000

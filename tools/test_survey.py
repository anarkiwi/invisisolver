"""The survey measures a story that a script wins, and reads the facts of an analysis."""

import argparse
import shutil

import dezorkify as dz
import numpy as np
import pytest

from tools import survey

FACTS = """module attributes {z.assumes = ["LEGAL", "TABLES"], z.bytes = dense<"0x03">} {
  %1 = z.get 3 {z.globals = [#z.numbers<7>, #z.numbers<0>, #z.numbers<2, 5>, unit]}
  %2 = z.dispatch %1() [] {z.assumes = ["REFERRED"]}
  %3 = z.dispatch %1(%2) [@r1, @r2]
  z.stop {z.never, z.globals = [#z.numbers<7>, #z.numbers<1>, #z.range<0 to 9 by 1>, unit]}
}"""


def test_facts_are_counted():
    """Kinds of globals, dead operations and open dispatches come from the text of the facts."""
    found = survey.analyzed(FACTS)
    assert found["globals"] == {"constant": 1, "flag": 1, "range": 1, "unknown": 1}
    assert (found["never"], found["dispatch_open"]) == (1, 1)
    assert found["assumes"] == ["LEGAL", "TABLES"]
    assert survey.kind({"#z.numbers<2, 5>", "#z.numbers<9>"}) == "set"


def test_mask_keeps_only_the_named_bytes():
    """States differ under a mask only in the bytes that it keeps."""
    program = dz.Program.open("target/counter.z3")
    start = program.start().states
    turns = start.run(["look", "qzxv"])
    row, first, _ = turns.changes()
    kept = np.zeros(program.info()["map"]["static"], bool)
    assert len(turns.states.unique(survey.mask(kept))) == 1
    kept[first[row == 0][0]] = True
    assert not turns.states[:1].same(start, survey.mask(kept))[0]


@pytest.mark.skipif(not shutil.which("dezorkify"), reason="needs the dezorkify command")
def test_zork_is_measured(tmp_path):
    """The measures of Zork I agree with each other and with its tables."""
    args = argparse.Namespace(
        solver="target/release/invisisolver", dezorkify="dezorkify", image=None
    )
    args.seeds, args.samples = 2, 3
    row = survey.measure("zork1", args)
    size, play = row["static"], row["solution"]
    assert (size["version"], size["objects"], size["words"]) == (3, 250, 684)
    assert row["pcode"]["functions"] == size["routines"]
    assert row["pcode"]["random"] == size["random_sites"]
    assert play["final_score"] == 350 and play["score_gains"] > 20
    assert len(play["turns"]) == 2 and play["covered"] < play["covered_with_probes"]
    assert play["covered_with_probes"] < size["instructions"]
    for probe in play["probes"]:
        world, wide = probe["distinct"]
        assert 1 < world < wide <= probe["tried"] == play["lines"]
        assert 0 < probe["survive"] <= probe["tried"]
        assert probe["words_distinct"][0] <= probe["words_distinct"][1] <= size["words"]
    (tmp_path / "zork1.json").write_text(survey.json.dumps(row), encoding="utf-8")
    tables = survey.report(tmp_path).split("\n\n")
    assert [t.count("| zork1 |") for t in tables] == [1, 1, 1]
    assert f"| {play['lines']} |" in tables[2]

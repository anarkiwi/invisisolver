"""Check guard scoring, reversible bindings and paired prompt predictions."""

from collections import Counter
import json

import pytest

from tools import fidelity, invert


def test_unify():
    """Address and value uses of a parameter must agree."""
    terms = ("direct", "parent", "direct")
    assert invert.unify(terms, (7, "parent", 8), {}) is None
    assert invert.unify(terms, (7, "parent", 7), {}) == {"direct": 7}
    assert (
        invert.unify(("actor", "parent", "room"), (1, "parent", 2), {"room": 3}) is None
    )


def test_inverse():
    """A correct parameter match can still predict a second, spurious write."""
    move = {
        "op": "move",
        "object": "direct",
        "value": "indirect",
        "guards": [["indirect", 11, 1]],
    }
    flag = {"op": "set_attribute", "object": "direct", "value": 5, "guards": []}
    index = invert.Inverse(
        {
            "forms": [{"routine": 10, "arity": 2}],
            "handlers": {"10": [move, flag]},
            "exits": {},
        }
    )
    state = {"parent:1": 5, "parent:2": 1, "attribute:3:11": 1, "attribute:2:5": 0}
    net = {(2, "parent", 3)}
    options = set(index.candidates(1, state, net))
    assert options == {(10, 2, 3, None)}
    assert not list(index.exact(1, state, options, net))
    assert list(index.exact(1, state, options, net | {(2, 5, 1)})) == [(10, 2, 3, None)]
    assert not list(index.candidates(1, {**state, "attribute:3:11": 0}, net))


def test_guards():
    """Count a rejected real effect, an unmodeled effect and one bad permission."""
    row = {
        "globals": [],
        "objects": [{"id": 1, "set": [2, 4], "cleared": [], "properties": []}],
        "properties": [],
        "writes": [],
    }
    raw = {(1, 2, 1), (1, 3, 1), (1, 5, 1)}
    counts = Counter()
    diff = fidelity.effects(counts, [(raw, {(1, 3, 1)}, {10})], row, {})
    assert counts["guard_fn"] == 1 and counts["guard_tn"] == 1
    assert counts["guard_fp"] == 1 and counts["object_fn"] == 2
    assert diff["missing"] == [(1, 2, 1), (1, 4, 1)]
    assert diff["skipped"] == [10] and counts["missing_untraced"] == 2
    assert list(fidelity.alternates(["look", "wait", "wait"])) == [
        "inventory",
        "look",
        "look",
    ]


def test_event():
    """A wrapping counter forecasts a site only under its containment guard."""
    event = {
        "slot": 2,
        "actor": 5,
        "container": 7,
        "inside": True,
        "trigger": 0,
        "delta": 1,
        "effect": 9,
        "routine": 4,
        "random": False,
    }
    state = {"global:2": 65535, "parent:5": 7}
    assert list(fidelity.forecast([event, dict(event, random=True)], state)) == [(4, 9)]
    assert not list(fidelity.forecast([event], dict(state, **{"parent:5": 8})))


def test_fidelity(tmp_path, capsys):
    """A timed bulkhead and pod entry are absent from the literal move model."""
    commands = ["wait"] * 8 + ["in", "get into webbing"]
    row = {"solved": 1, "length": len(commands), "commands": commands}
    evidence = tmp_path / "evidence.json"
    evidence.write_text(
        json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8"
    )
    fidelity.main(["target/planetfall.z3", str(evidence)])
    result = json.loads(capsys.readouterr().out)["seeds"]["1"]
    assert result["counts"]["main"]["turns"] == result["counts"]["fork"]["turns"] == 10
    open_door = result["turns"][7]["main"]
    assert open_door["missing"] == [[182, 11, 1]]
    assert open_door["last_writes"][0]["callback"]["routine"] == 30308
    assert [52, "parent", 167] in result["turns"][8]["main"]["observed"]
    last = result["turns"][9]
    assert last["main"]["inverse"]["hit"] and not last["main"]["inverse"]["exact"]
    assert last["fork"]["command"] == "in"
    with pytest.raises(ValueError, match="incomplete"):
        fidelity.run(None, None, None, 1, dict(row, solved=0))


def test_callback_dispatch():
    """A table load alone cannot distinguish an event from grammar dispatch."""
    schema = {"forms": [{"routine": 42, "preaction": 44}], "registered": [44, 46]}
    index = fidelity.dispatch_index(schema)
    assert [
        fidelity.dispatch_kind({"routine": k, "table_word": 123}, index)
        for k in [42, 44, 46, 48]
    ] == ["grammar", "table", "registered", "table"]
    assert (
        fidelity.dispatch_kind({"routine": 46, "table_word": None}, index) == "indirect"
    )
    assert fidelity.dispatch_kind(None, index) == "direct"

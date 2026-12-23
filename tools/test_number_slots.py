"""Check decimal input recognition against related SSA recurrences."""

from tools.finite_grammar import number_slots


def test_number_slots():
    """Require a byte-derived digit and a base-ten recurrence on the stored phi."""
    defs = {
        "0": {"op": {"phi": [2, 7]}, "args": [{"input": 1}, {"ref": 4}]},
        "1": {"op": "byte_at", "args": [{"input": 0}, {"input": 2}]},
        "2": {"op": "sub", "args": [{"ref": 1}, {"word": 48}]},
        "3": {"op": "mul", "args": [{"ref": 0}, {"word": 10}]},
        "4": {"op": "add", "args": [{"ref": 3}, {"ref": 2}]},
    }
    store = {"op": {"store_global": 6}, "pc": 8, "args": [{"ref": 0}]}
    token = {
        "op": "store_word",
        "pc": 7,
        "args": [{"input": 1}, {"input": 0}, {"word": 901}],
    }
    done = {"return": {"word": 900}}
    functions = {"1": {"defs": defs, "effects": [store, token], "exits": {"8": done}}}
    assert not list(number_slots(functions))
    done["return"] = {"word": 901}
    assert list(number_slots(functions)) == [("global:6", 901)]
    defs["3"]["args"].reverse()
    defs["4"]["args"].reverse()
    assert list(number_slots(functions)) == [("global:6", 901)]
    for wrong in ([{"word": 16}, {"ref": 0}], [{"word": 10}, {"input": 1}]):
        defs["3"]["args"] = wrong
        assert not list(number_slots(functions))
    defs["3"]["args"] = [{"word": 10}, {"ref": 0}]
    defs["1"]["op"] = "word_at"
    assert not list(number_slots(functions))
    store["args"] = [{"ref": 3}]
    assert not list(number_slots(functions))

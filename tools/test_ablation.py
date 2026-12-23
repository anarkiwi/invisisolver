"""Exercise development decisions and witness provenance against a real ledger."""

import pytest
from stoneburner import Ledger

from tools import ablation


def evaluate(arm, seed):
    """The second seed needs one operator that the drop arm lacks."""
    solved = not (arm == "drop" and seed == 2)
    return {
        "solved": int(solved),
        "length": 1 if solved else None,
        "commands": ["act"] if solved else [],
        "diagnostics": {"missing": not solved},
        "executed": 4,
        "learned": 2 if arm == "reference" else 1,
        "edges": 1,
        "restored": int(arm == "recover"),
    }


def test_repair(tmp_path):
    """A directed repair must preserve surviving wins and link the loss."""
    out = tmp_path / "ablation"
    args = (out, {"story": "release"}, [1, 2])
    result = ablation.run(*args, evaluate)
    assert result["arms"]["drop"]["decision"] == "blocked"
    assert result["arms"]["recover"]["decision"] == "nominate"
    assert result["repairs"]["recover"]["restored"] == ["seed-2"]
    assert result["measurements"]["drop"]["seed-2"]["length"] == [1, None]
    with Ledger(out / "study.sqlite") as ledger:
        details = ledger.explain(
            result["study"], "drop", coordinate=("seed-2", "solved")
        )
        assert details["witnesses"]["/native/after/seed-2"]["diagnostics"]["missing"]
    assert ablation.run(*args, None) == result
    with pytest.raises(ValueError, match="changed ablation"):
        ablation.run(out, {"story": "another"}, [1, 2], None)


def test_protected_work(tmp_path):
    """Extra work blocks recovery even if all games still solve."""

    def extra(arm, seed):
        return {**evaluate(arm, seed), "executed": 4 + int(arm == "recover")}

    result = ablation.run(tmp_path / "study", {"story": "release"}, [1], extra)
    assert result["arms"]["recover"]["losses"] == [("seed-1", "executed")]


def test_bad_inputs(tmp_path):
    """Reject invalid seed inventories and inconsistent replay lengths."""
    with pytest.raises(ValueError, match="distinct"):
        ablation.run(tmp_path, {}, [1, 1], None)
    with pytest.raises(ValueError, match="inconsistent"):
        ablation.measure(
            "reference",
            {"seed-1": 1},
            lambda *_: {**evaluate("reference", 1), "length": 2},
        )

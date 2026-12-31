"""Certificate completeness, byte overlap, and conditional domains."""

import json
import sys

import pytest
import z3

from .writes import byte_after, check, main, prove, writes_byte


def _example():
    site = {
        "routine": 7,
        "pc": 11,
        "width": 2,
        "address": {
            "offset": 0,
            "terms": [
                {"scale": 1, "source": {"stack": 0}},
                {"scale": 2, "source": {"stack": 1}},
            ],
        },
    }
    ins = {
        "pc": 11,
        "op": "storew",
        "operands": [{"variable": 0}, {"variable": 0}, {"small": 1}],
    }
    ir = {
        "version": 3,
        "initial_memory": {"bytes": [0] * 256, "static_base": 180},
        "globals": [{"offset": 64}],
        "objects": [{"offset": 112}],
        "dependencies": {
            "table_writes": {"sites": [site], "end": 180, "assumptions": []}
        },
        "routines": [{"id": 7, "instructions": [ins]}],
    }
    return ir, site, ins


def test_prestate_and_wrap():
    """The two stack operands have different depths and a word crosses two bytes."""
    ir, site, ins = _example()
    assert check(ir, {12})["alias"] == {"possible": 1}
    solver = z3.Solver()
    solver.add(z3.BitVec("stack_0", 16) == 65535, z3.BitVec("stack_1", 16) == 1)
    solver.add(writes_byte(site, 2, 180))
    assert solver.check() == z3.sat
    assert solver.check(writes_byte(site, 1, 2)) == z3.unsat
    site["address"]["terms"][1]["source"]["stack"] = 0
    with pytest.raises(ValueError, match="mismatch"):
        prove(site, ins, 180)


def test_shared_pc():
    """A certificate in one routine cannot cover another with a shared PC."""
    ir, site, ins = _example()
    ir["routines"].append({"id": 10, "instructions": [ins]})
    with pytest.raises(ValueError, match="missing writes"):
        check(ir, set())
    ir["dependencies"]["table_writes"]["sites"].append(dict(site))
    with pytest.raises(ValueError, match="duplicate"):
        check(ir, set())


@pytest.mark.parametrize(
    ("offset", "alias"), [(4, "disjoint"), (8, "possible"), (179, "fault")]
)
def test_literal(offset, alias):
    """A one-byte overlap counts. A word straddling static memory faults."""
    ir, site, ins = _example()
    ins["operands"][:2] = [{"large": offset}, {"small": 0}]
    site["address"] = {"offset": offset, "terms": []}
    assert check(ir, {9})["alias"] == {alias: 1}
    site["address"]["offset"] += 1
    with pytest.raises(ValueError, match="mismatch"):
        check(ir, {9})


def test_bounds_and_records():
    """Run each query with weaker assumptions before crediting a stronger one."""
    ir, site, _ = _example()
    site["domain"] = {
        "base": {"numbers": [32, 64]},
        "index": {"range": [-2, 2, 2]},
        "ends": [],
    }
    assert check(ir, {66})["alias"] == {"domain": 1}
    assert check(ir, {65})["alias"] == {"possible": 1}
    site["records"] = [{"queue": 0, "offset": 0}]
    ir["effect_paths"] = {"queues": [{"initial_base": 32, "stride": 4, "limit": 12}]}
    assert check(ir, {65})["alias"] == {"records": 1}
    site["domain"]["ends"] = [{"start": 5, "end": 10}]
    assert check(ir, {65})["alias"] == {"inconsistent": 1}


def test_cli(tmp_path, monkeypatch, capsys):
    """The target includes the low byte of a global and each object's flag byte."""
    ir, site, ins = _example()
    ins.update(op="storeb", operands=[{"variable": 1}, {"small": 1}, {"small": 0}])
    site.update(
        width=1,
        address={"offset": 1, "terms": [{"scale": 1, "source": {"variable": 1}}]},
    )
    smt = tmp_path / "writes.smt2"
    source = tmp_path / "ir.json"
    source.write_text(json.dumps(ir), encoding="utf-8")
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "writes",
            str(source),
            "--global-slot",
            "0",
            "--attribute",
            "4",
            "--smt",
            str(smt),
        ],
    )
    main()
    result = json.loads(capsys.readouterr().out)
    assert result["proved"] == 1 and result["alias"] == {"possible": 1}

    checker = z3.Solver()
    checker.from_file(str(smt))
    assert checker.check() == z3.unsat


def test_regress_byte_to_operands():
    """The desired low byte selects the index even when the word calculation wraps."""
    _, site, _ = _example()
    base, index = z3.BitVecs("stack_0 stack_1", 16)
    solver = z3.Solver()
    solver.add(base == 65534)
    solver.add(
        byte_after(site, 9, 128, z3.BitVecVal(0, 8), z3.BitVecVal(0xABCD, 16)) == 0xCD
    )
    assert solver.check(index == 5) == z3.sat
    assert solver.check(index == 32773) == z3.sat
    assert solver.check(index != 5, index != 32773) == z3.unsat


def test_singleton():
    """Prove a single conditional start independently of the encoded operands."""
    ir, site, _ = _example()
    site["domain"] = {
        "base": {"numbers": [40]},
        "index": {"range": [1, 1, 1]},
        "ends": [],
    }
    result = check(ir, {43})
    assert result["sites"][0]["single_start"] == 42
    assert result["alias"] == {"possible": 1}


def test_project_distinct_addresses():
    """Projection keeps tight extrema and a shared stride even with holes."""
    ir, site, _ = _example()
    site["domain"] = {
        "base": {"numbers": [102, 108, 132, 136]},
        "index": {"numbers": [0]},
        "ends": [],
    }
    result = check(ir, {103})
    assert result["sites"][0]["start_range"] == [102, 136, 2]

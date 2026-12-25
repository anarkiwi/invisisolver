"""Regression cases for guarded interprocedural flow and model queries."""

import pytest
from tools import domains, model
from tools.flow import ALL, Routine, predicates


def test_forward_and_return():
    """A callee uses a default and forwards a guarded formal to a third routine."""
    arg = {"input": 0}
    call = {"op": "call", "pc": 102, "args": [{"word": 100}, arg]}
    ir = {
        "operators": {"100": {}},
        "functions": {
            "100": {
                "defaults": [0],
                "defs": {
                    "0": {"op": "eq_any", "args": [arg, {"word": 4}, {"word": 9}]}
                },
                "tests": {"101": {"value": {"ref": 0}}},
                "guards": {"102": [[101, True]]},
                "effects": [call],
            },
            "200": {
                "defaults": [0, 12],
                "defs": {},
                "effects": [{"op": "call", "pc": 204, "args": [{"word": 150}, arg]}],
                "blocks": {"205": [205]},
                "exits": {"205": {"return": {"result": 204}}},
            },
            "300": {
                "defaults": [0],
                "defs": {"0": {"op": "add", "args": [arg, {"word": 1}], "pc": 302}},
                "blocks": {"302": [302]},
                "exits": {"302": {"return": {"ref": 0}}},
            },
        },
    }
    fields = {"global:0": {"initial": 0}}
    row = {"routine": 100, "pc": 108, "target": "global:0", "value": {"result": 102}}
    flow = domains.solve(fields, [row], ir)
    assert fields["global:0"]["domain"] == [{"step": 65536, "residues": [0, 5, 10]}]
    assert flow.values["200:input:1"] == 1 << 12
    target = {
        "routine": 200,
        "pc": 204,
        "target": "parent:*",
        "args": [arg, {"word": 1}],
        "value": {"word": 1},
    }
    model.specialize(target, flow)
    assert model.affects(target, {"parent:4"})
    assert model.affects(target, {"parent:9"})
    assert not model.affects(target, {"parent:5"})
    ir["operators"]["200"] = {}
    domains.solve(fields, [row], ir)
    assert fields["global:0"]["domain"] == [{"step": 1, "residues": [0]}]


@pytest.mark.parametrize("version", [0, 1])
def test_counter_limit(version):
    """A new memory version must invalidate the earlier comparison."""

    def read(pc):
        return {"global": {"slot": 0, "at": pc}}

    fn = {
        "defs": {
            "1": {"op": "signed_lt", "args": [read(10), {"word": 3}], "pc": 10},
            "2": {"op": "add", "args": [read(14), {"word": 1}], "pc": 14},
        },
        "tests": {"10": {"value": {"ref": 1}}},
        "guards": {"14": [[10, True]]},
    }
    memory = {
        "reads": [
            {"cell": {"global": 0}, "pc": pc, "version": v}
            for pc, v in [(10, 0), (14, version)]
        ]
    }
    fields = {"global:0": {"initial": 0}}
    row = {"target": "global:0", "routine": 8, "pc": 14, "value": {"ref": 2}}
    domains.solve(fields, [row], {"functions": {"8": fn}, "memory": {"8": memory}})
    result = fields["global:0"]["domain"]
    if version == 0:
        assert result == [{"step": 65536, "ranges": [[0, 3]]}]
        assert domains.contains(result, 3) and not domains.contains(result, 4)
    else:
        assert result == [{"step": 1, "residues": [0]}]


def test_signed_and_negated():
    """Check signed ordering and polarity across the sign boundary."""
    arg = {"input": 0}
    expr = {"op": "signed_gt", "args": [{"word": 0}, arg]}
    assert list(predicates(expr)) == [(arg, ((1 << 32768) - 1) << 32768)]
    fn = {
        "defs": {"0": expr},
        "tests": {"4": {"value": {"ref": 0}}},
        "guards": {"5": [[4, False]]},
    }
    assert Routine("1", fn, {}).mask(arg, 5) == (1 << 32768) - 1
    rows = domains.domain(ALL ^ (1 << 17))
    assert not domains.contains(rows, 17)
    assert domains.contains(rows, 18)
    assert domains.closure(1, -1, ALL ^ (1 << 65533)) == 1 | (1 << 65535) | (1 << 65534)


def test_loop_join():
    """The back edge carries the loop guard, and the fourth local starts at its default."""
    fn = {
        "defaults": [0, 0, 0, 1],
        "defs": {
            "0": {
                "op": {"phi": [100, 120]},
                "pc": 108,
                "args": [{"input": 3}, {"ref": 1}],
            },
            "1": {"op": "add", "pc": 112, "args": [{"ref": 0}, {"word": 1}]},
            "2": {"op": "signed_gt", "pc": 114, "args": [{"ref": 1}, {"word": 9}]},
        },
        "tests": {"114": {"value": {"ref": 2}}},
        "guards": {"120": [[114, False]]},
    }
    flow = domains.solve({}, [], {"operators": {"100": {}}, "functions": {"100": fn}})
    assert list(domains.members(flow.values["100:ref:0"])) == list(range(1, 10))
    row = {
        "routine": 100,
        "pc": 120,
        "target": "array:0:*:2",
        "args": [{"word": 10}, {"ref": 1}],
        "value": {"word": 0},
    }
    model.specialize(row, flow)
    assert model.affects(row, {"array:0:9:2"})
    assert not model.affects(row, {"array:0:10:2"})


def test_computed_store():
    """A computed number reaches the globals its operand can name, transitively."""
    fields = {
        f"global:{slot}": {"initial": initial, "width": 2, "address": 64 + 2 * slot}
        for slot, initial in enumerate([18, 0, 19, 0, 7])
    }

    def store(pc, slot, value):
        number = {"global": {"slot": slot, "at": pc}}
        return {
            "routine": 1,
            "pc": pc,
            "target": "global:*",
            "args": [number, {"word": value}],
            "value": {"word": value},
        }

    first, second = store(10, 0, 19), store(11, 2, 5)
    ir = {"functions": {"1": {"defs": {}}}, "operators": {"1": []}}
    flow = domains.solve(fields, [first, second], ir)
    reached = {k: list(domains.members(flow.values[k])) for k in fields}
    assert reached == {
        "global:0": [18],
        "global:1": [0],
        "global:2": [19],
        "global:3": [0, 5],
        "global:4": [7],
    }
    model.specialize(first, flow)
    assert model.affects(first, ["global:2"])
    assert not model.affects(first, ["global:3"])
    assert domains.slots(1 << 300) == (1 << 240) - 1

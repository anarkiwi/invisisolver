"""Exercise joint regression and story-only transition extraction."""

from itertools import product
import json
from pathlib import Path

import pytest

from tools import bindings, finite, finite_grammar, finite_plan
from tools.test_producers import lift


def test_interference():
    """Relaxed domains can contain every target despite mutually exclusive writes."""
    initial = {"x": 0, "y": 0}
    rules = [
        {"guards": [], "effects": {"x": 1, "y": 0}},
        {"guards": [["x", [0], False]], "effects": {"x": 0, "y": 1}},
        {"guards": [["x", [0], True], ["x", [1], True]], "effects": {"x": 2}},
        {
            "guards": [],
            "effects": {"y": 2},
            "params": [["action", [4], False]],
            "actions": [4],
        },
    ]
    domains, enabled = finite_plan.closure(initial, rules)
    assert enabled == [0, 1] and domains == {"x": {0, 1}, "y": {0, 1}}
    report = {
        "initial": initial,
        "domains": domains,
        "rules": rules,
        "enabled": enabled,
    }
    assert finite_plan.search(report, {"x": 1, "y": 1}, 100)["status"] == "exhausted"
    assert finite_plan.search(report, {"y": 1}, 1)["status"] == "bounded"
    assert finite_plan.search(report, {"y": 1}, 10)["rules"] == [0, 1]
    assert finite_plan.search(report, {"y": 2}, 10)["fields"] == ["y"]
    assert finite_plan.regress([], rules[2], domains) is None


def test_repair(capsys):
    """Recover the socket predicates and joint installation without a replay."""
    finite.main(
        ["target/planetfall.z3", "--terminal-pc", "78302", "--goal", '{"global:55":1}']
    )
    report = json.loads(capsys.readouterr().out)
    check_pod(report)
    check_teleport(report)
    check_counter(report)
    check_decrement(report)
    path = report["plan"]["rules"]
    steps = [report["rules"][i] for i in path]
    assert {r["pc"] for r in steps[:-1]} == {75295, 75524}
    repair = steps[-1]
    assert path[-1] in report["victory"]["rules"]
    assert repair["effects"] == {"global:55": 1, "parent:84": 176}
    assert ["parent:71", [176], False] in repair["guards"]
    assert ["direct", [84], True] in repair["params"]
    assert ["indirect", [176], True] in repair["params"]
    assert report["domains"]["global:55"] == [0, 1]
    assert any(r.get("exit") and "parent:52" in r["effects"] for r in report["rules"])
    assert any(
        r["effects"].get("parent:84") == 52 and ["direct", [84], True] in r["params"]
        for r in report["rules"]
    )


def check_teleport(report):
    """Bind the typed number and require the matching caller state."""
    story = Path("target/planetfall.z3")
    index = bindings.compile_index(story, lift(story))
    token = report["number_token"]
    (match,) = bindings.parse_number(index, "type 384", token)
    for command in ("type", "type 12 34", "type 65536"):
        assert not list(bindings.parse_number(index, command, token))
    assert not list(bindings.parse_number(index, "type 384", None))
    (rule,) = [r for r in report["rules"] if r["pc"] == 56390]
    assert match["routine"] == rule["routine"]
    assert [52378, 52393] in rule["sites"]
    rel = finite_plan.Relation(rule)
    state = {"global:0": 3, "global:143": 1}
    params = {**match, "action": 116}
    assert rel.forward(state, params) == {"global:0": 146, "parent:52": 146}
    for key in ("number", "action", "direct"):
        assert rel.forward(state, {**params, key: 0}) is None
    for key in state:
        assert rel.forward({**state, key: 0}, params) is None
    check_route(report, report["initial"] | state | {"parent:52": 3})


def check_route(report, start):
    """Find a joint route and carry every predicted write into the next move."""
    route = finite_plan.search(
        dict(report, initial=start), {"parent:52": 137, "global:0": 137}, 10000
    )
    rooms = []
    for i in route["rules"]:
        writes = finite_plan.Relation(report["rules"][i]).forward(start)
        start.update(writes)
        assert start["parent:52"] == start["global:0"]
        rooms.append(start["global:0"])
    assert rooms == [146, 82, 16, 137]


def check_decrement(report):
    """Regress the repair through a draw and both decrement branches."""
    goal = {"global:55": 1, "global:59": 1, "global:117": 1}
    plan = finite_plan.search(report, goal, 10000)
    state = report["initial"].copy()
    counter = []
    for index in plan["rules"]:
        writes = finite_plan.Relation(report["rules"][index]).forward(state)
        state.update(writes)
        if "global:187" in writes:
            counter.append(writes["global:187"])
    assert counter == [2, 1, 0]
    assert goal.items() <= state.items()
    draws = [r for r in report["rules"] if r["pc"] == 72900]
    assert {r["effects"]["global:187"] for r in draws} == {2, 3}
    assert all(72896 in r["gaps"] for r in draws)


def check_counter(report):
    """The clock tests the incremented word and resets before returning."""
    assert report["domains"]["global:158"] == list(range(24))
    rules = [finite_plan.Relation(r) for r in report["rules"] if r["routine"] == 35422]
    state = report["initial"] | {
        "global:24": 1,
        "global:192": 10,
        "global:118": 65535,
        "global:158": 22,
        "global:0": 103,
        "global:3": 1,
        "global:113": 1,
    }
    (step,) = [writes for r in rules if (writes := r.forward(state))]
    assert step == {"global:158": 23, "global:192": 5}
    state.update(step)
    (reset,) = [r for r in rules if r.forward(state)]
    assert reset.forward(state) == {
        "global:158": 0,
        "global:192": 0,
        "global:24": 0,
        "global:118": 0,
        "global:113": 0,
        "global:3": 0,
        "attribute:76:19": 1,
        "attribute:76:11": 1,
    }
    domains = {k: frozenset(report["domains"][k]) for k in reset.guards}
    before = dict(reset.preimage([("global:158", {0}), ("global:3", {0})], domains))
    assert before["global:158"] == {23}
    assert before["global:192"] == {5}


def _enumerate(rule, state, action):
    """Interpret the unnormalized fixture directly for a fully bound command."""
    binding = {"action": action}
    if action not in rule["actions"]:
        return None
    for tests, values in ((rule["guards"], state), (rule["params"], binding)):
        if any((values[k] in choices) != required for k, choices, required in tests):
            return None
    return state | rule["effects"]


def _predecessors(relation, domains, required, action):
    """Enumerate a symbolic preimage over the small product space."""
    pre = relation.preimage(required, domains, {"action": action})
    if pre is None:
        return set()
    values = dict(pre)
    return set(product(*(values.get(k, domain) for k, domain in domains.items())))


def test_query_equivalence():
    """Compare all complete states and joint goals for paired guard tests."""
    domains = {0: frozenset(range(3)), 65536: frozenset(range(2))}
    states = list(product(*domains.values()))
    guard_options = [
        (0, [0, 1], True),
        (0, [0], False),
        (0, [1, 2], False),
        (65536, [1], True),
    ]
    for guards in product(guard_options, repeat=2):
        rule = {
            "actions": [0, 1],
            "params": [["action", [0], False]],
            "guards": guards,
            "effects": {0: 2},
        }
        relation = finite_plan.Relation(rule)
        for action in range(3):
            table = {}
            for row in states:
                state = dict(zip(domains, row, strict=True))
                after = _enumerate(rule, state, action)
                effect = relation.forward(state, {"action": action})
                assert effect == (None if after is None else {0: 2})
                if after is not None:
                    table[row] = tuple(after.values())
            for goal in states:
                required = [
                    (k, frozenset([v])) for k, v in zip(domains, goal, strict=True)
                ]
                assert _predecessors(relation, domains, required, action) == {
                    r for r, out in table.items() if out == goal
                }
        for row in states:
            _check_closure(rule, relation, dict(zip(domains, row, strict=True)))


def _check_closure(rule, relation, state):
    """A single constant assignment cannot generate more values by repetition."""
    possible = [state]
    possible.extend(
        after for a in range(3) if (after := _enumerate(rule, state, a)) is not None
    )
    reached, enabled = finite_plan.closure(state, [relation])
    assert reached == {k: {s[k] for s in possible} for k in state}
    assert bool(enabled) == (len(possible) > 1)


def test_sparse_conditions():
    """Negative tests need known inputs and rejected actions have no preimage."""
    rule = {
        "guards": [[1, [3], False]],
        "params": [["action", [4], True]],
        "actions": [2],
        "effects": {2: 4},
    }
    assert not finite_plan.compatible(rule)
    assert finite_plan.regress([], rule, {1: {0, 1}}) is None
    relation = finite_plan.Relation(dict(rule, actions=[4]))
    assert relation.forward([0]) is None
    assert relation.forward([0, 0]) == {2: 4}
    assert relation.forward({1: 0}, {}) is None
    assert relation.preimage([(2, {4})], {1: {0, 1}}) == frozenset()
    assert relation.preimage([(1, {0}), (1, {1})], {1: {0, 1}}) is None


def check_pod(report):
    """UP shares an exit routine with EAST but takes a different branch."""
    for direction in (21, 25):
        (entry,) = [
            r for r in report["rules"] if r.get("exit") == f"property:56:{direction}"
        ]
        assert not entry["gaps"]
        rel = finite_plan.Relation(entry)
        assert rel.forward({"parent:52": 56, "attribute:182:11": 0}) is None
        assert rel.forward({"parent:52": 56, "attribute:182:11": 1}) == {
            "parent:52": 167,
            "global:0": 167,
        }
    (up,) = [r for r in report["rules"] if r.get("exit") == "property:167:23"]
    assert up["effects"] == {"parent:52": 96, "global:0": 96, "global:133": 30}
    assert ["attribute:182:11", [1], True] in up["guards"]
    assert all(
        r["effects"]["parent:52"] != 96
        for r in report["rules"]
        if r.get("exit") == "property:167:29"
    )


def test_ambiguous_open_bit():
    """An ambiguous OPEN handler leaves door checks unresolved."""
    report = {
        "grammar": {
            "forms": [
                {"routine": 7, "templates": [{"template": "open <direct>"}]},
                {"routine": 8, "templates": [{"template": "go <direct>"}], "action": 2},
            ]
        },
        "exits": [{"object": 1, "to": 2, "door": 3, "field": "property:1:25"}],
        "objects": {"2": {}, "3": {}},
    }
    sites = {
        7: [
            {
                "op": "set_attribute",
                "object": "direct",
                "value": bit,
                "guards": [["direct", bit, 0]],
            }
            for bit in (0, 1)
        ]
    }
    (move,) = finite_grammar.moves(report, [4], None, sites)
    assert move["gaps"] == ["property:1:25"]
    assert move["guards"] == [["parent:4", [1], True]]


def test_cellar():
    """The cellar return requires the trap door and the global enable flag."""
    result = finite.compile_story(
        Path("target/zork1.z3"), Path("target/release/invisisolver")
    )
    (move,) = [r for r in result["rules"] if r.get("exit") == "property:75:22"]
    rel = finite_plan.Relation(move)
    state = {"parent:44": 75, "global:126": 1, "attribute:240:11": 1}
    assert rel.forward(state) == {"parent:44": 33, "global:0": 33}
    for k in state:
        assert rel.forward({**state, k: 0}) is None


def test_robot_moves():
    """Robot destinations follow the addressed actor and the shared room copy."""
    result = finite.compile_story(
        Path("target/suspended.z3"), Path("target/release/invisisolver")
    )
    moves = [r for r in result["rules"] if r.get("exit") == "property:151:26"]
    assert {k for r in moves for k in r["effects"] if k.startswith("parent:")} == {
        f"parent:{a}" for a in [142, 144, 146, 149, 152, 155, 158]
    }
    (sensa,) = [r for r in moves if "parent:152" in r["effects"]]
    assert sensa["effects"] == {"parent:152": 157, "global:196": 157}
    rel = finite_plan.Relation(sensa)
    binding = {"direct": 26, "actor": 152, "action": sensa["actions"][0]}
    assert rel.forward({"parent:152": 151}, binding)
    assert rel.forward({"parent:152": 151}, dict(binding, actor=149)) is None


def test_signed_translation():
    """Compare shifted signed guards and modular inverses against scalar V3 arithmetic."""
    domains = {"x": frozenset([65533, 65534, 65535, 0, 1, 2, 32766, 32767, 32768])}
    for op, bound, offset, truth in product(
        ["signed_lt", "signed_gt"], [1, 65535], [-1, 1], [True, False]
    ):
        relation = finite_plan.Relation(
            {
                "guards": [["x", {op: bound, "offset": offset}, truth]],
                "deltas": {"x": offset},
                "effects": {"flag": 1},
            }
        )
        expected = {}
        signed_bound = bound if bound < 32768 else bound - 65536
        for x in domains["x"]:
            y = (x + offset) & 65535
            signed_y = y if y < 32768 else y - 65536
            comparison = (
                signed_y < signed_bound
                if op == "signed_lt"
                else signed_y > signed_bound
            )
            if comparison == truth:
                expected[x] = y
            assert relation.forward({"x": x}) == (
                {"x": y, "flag": 1} if x in expected else None
            )
        for target in [{0, 65535}, {32767, 32768}]:
            preimage = relation.preimage([("x", target), ("flag", {1})], domains)
            actual = (
                set() if preimage is None else dict(preimage).get("x", domains["x"])
            )
            assert actual == {x for x, y in expected.items() if y in target}
        assert relation.preimage([("flag", {0})], domains) is None


def test_counter_activation():
    """Check late seeds, negative guards, wraparound and competing translations."""
    initial = {"x": 65534, "enable": 0, "done": 0}
    rules = [
        {"guards": [["x", [1], False]], "deltas": {"x": 1}},
        {"guards": [["x", [1], True]], "effects": {"enable": 1}},
        {"guards": [["enable", [1], True]], "effects": {"x": 65531}},
        {"guards": [["x", [65531, 65532], True]], "deltas": {"x": 1}},
        {"guards": [["x", [65533], True]], "effects": {"done": 1}},
    ]
    domains, enabled = finite_plan.closure(initial, rules)
    assert domains == {
        "x": {65531, 65532, 65533, 65534, 65535, 0, 1},
        "enable": {0, 1},
        "done": {0, 1},
    }
    report = {
        "domains": domains,
        "enabled": enabled,
        "initial": initial,
        "rules": rules,
    }
    plan = finite_plan.search(report, {"done": 1, "x": 65533}, 100)
    assert plan["status"] == "witness"
    state = initial.copy()
    for idx in plan["rules"]:
        state.update(finite_plan.Relation(rules[idx]).forward(state))
    assert state == {"x": 65533, "enable": 1, "done": 1}
    assert len(plan["rules"]) == 8


def test_counter_stride():
    """Alternating self edges must close over new residues without escaping guards."""
    moves = [
        {"guards": [["x", [0, 4], True]], "deltas": {"x": 2}},
        {"guards": [["x", [2], True]], "deltas": {"x": 2}},
        {"guards": [["x", [6], True]], "deltas": {"x": -1}},
        {"guards": [["x", [5], True]], "deltas": {"x": 2}},
    ]
    for order in (moves, list(reversed(moves))):
        domains, enabled = finite_plan.closure({"x": 0}, order)
        assert domains["x"] == {0, 2, 4, 5, 6, 7}
        assert len(enabled) == len(moves)
    wide = finite_plan.Relation({"deltas": {"x": -2}})
    assert wide.forward({}) is None
    domain, _ = finite_plan.closure({"x": 1}, [wide])
    assert domain["x"] == set(range(1, 65536, 2))
    with pytest.raises(ValueError, match="overlap"):
        finite_plan.Relation({"deltas": {"x": 1}, "effects": {"x": 0}})

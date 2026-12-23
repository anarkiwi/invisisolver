"""Exercise joint regression and story-only transition extraction."""

from itertools import product
import json
from pathlib import Path

from tools import finite, finite_plan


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
    (up,) = [r for r in report["rules"] if r.get("exit") == "property:167:23"]
    assert up["effects"] == {"parent:52": 96, "global:0": 96, "global:133": 30}
    assert ["attribute:182:11", [1], True] in up["guards"]
    assert all(
        r["effects"]["parent:52"] != 96
        for r in report["rules"]
        if r.get("exit") == "property:167:29"
    )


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

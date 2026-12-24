"""Exercise transport constraints on small directed maps."""

from functools import partial
from types import SimpleNamespace

import pytest

from tools import story_access as access, containment


def roads(*edges):
    """Compile one-way links with distinct destinations."""
    return {"edges": [{"object": u, "to": v, "directions": ["n"]} for u, v in edges]}


def world():
    """Two indivisible loads, a reserve, and an inventory with a nested key."""
    parents = {1: 10, 2: 10, 3: 11, 4: 12, 5: 1, 6: 5, 7: 1}
    state = {f"parent:{k}": v for k, v in parents.items()}
    state.update({f"attribute:{obj}:3": 0 for obj in parents})
    state.update(
        {
            "property:2:2": 4,
            "property:3:2": 6,
            "property:4:2": 7,
            "default:2": 1,
            "global:1": 10,
        }
    )
    return SimpleNamespace(
        loads=[{"actor": 1, "excluded": 3, "limit": 1, "property": 2}],
        player=1,
        actor="parent:1",
        initial=state,
        homes=lambda item: {parents[item]},
        lexicon=(parents, {obj: [f"item{obj}"] for obj in parents}, {}),
    )


def pickup(c, item):
    """Bind an inventory assignment to a planned pickup."""
    site = {"item": item, "rows": [], "test": [f"parent:{item}", [c.player], True]}
    return (next(iter(c.homes(item))), partial(access.collect, c, site, False), None)


def test_light():
    """At the exact capacity limit no offload or return route is required."""
    c = world()
    c.initial["global:1"] = 11
    plan = access.Access(c, roads((10, 11)), [])
    plan.add(10, "get item2")
    plan.steps.append(pickup(c, 3))
    assert not access.freight(c, plan.steps, 2)
    access.cache(plan, 2, 99, set())
    assert [cmd for _, cmd, _ in plan.steps if isinstance(cmd, str)] == [
        "get item2",
        "open item2",
    ]
    c.loads.clear()
    assert not access.freight(c, plan.steps, 2)


def test_multiple(monkeypatch):
    """Use one deposit and release the first tool only after its last use."""
    c = world()
    plan = access.Access(c, roads((12, 13), (13, 10), (10, 14), (12, 14)), [])
    plan.add(10, "get item2")
    plan.steps.append(pickup(c, 3))
    plan.achieve(11, [["parent:3", [1], True]])
    plan.steps.append(pickup(c, 4))
    assert access.freight(c, plan.steps, 2) == [1, 3]
    access.cache(plan, 2, 14, set())
    assert [(room, cmd) for room, cmd, _ in plan.steps if isinstance(cmd, str)] == [
        (10, "get item2"),
        (10, "drop item2"),
        (10, "get item2"),
        (10, "open item2"),
    ]
    clears = [
        cmd for _, cmd, _ in plan.steps if getattr(cmd, "func", None) is access.release
    ]
    assert [cmd.args[-1] for cmd in clears] == [{3, 4}, {4}, set()]
    state = c.initial | {"parent:3": 1}
    monkeypatch.setattr(access.joint_replay, "prompt", lambda *_: state)
    assert access.release(c, 12, {6}, None, []) == ["drop item3 and item7"]
    assert not access.release(c, 12, {6, 3, 7}, None, [])


def test_staging():
    """Respect direction and total distance, including the pickup itself."""
    steps = [(i, None, None) for i in range(4)]
    graph = roads((3, 0), (0, 4), (3, 1), (1, 4), (3, 2), (2, 1))
    assert access.staging(graph, steps, 2, 4) == (2, 1)
    assert access.staging(roads((3, 2), (2, 4)), steps, 2, 4) == (2, 2)
    with pytest.raises(ValueError, match="no reachable deposit"):
        access.staging(roads((3, 4)), steps, 2, 4)


def test_capacity(monkeypatch):
    """Preserve a requested key inside a carrier, including its ancestors."""
    c = world()
    c.initial["property:5:8"] = 13
    c.index = SimpleNamespace(functions={1: {}})
    c.roles = {}
    monkeypatch.setattr(
        access.joint_inventory, "carrier", lambda *_: (5, {"routine": 1})
    )
    monkeypatch.setattr(access.joint_inventory, "capacity", lambda *_: 8)
    assert not list(access.make_space(c, {3}, {3}))
    assert list(access.make_space(c, {3, 4}, {3, 4})) == [6]
    assert not list(access.make_space(c, {3, 4}, {3, 4, 6}))


def test_provision():
    """Regress a locked passage through the local tool before staging a reserve."""
    c = world()
    c.initial.update({"parent:7": 9, "lock": 1})
    c.homes = lambda item: {c.initial[f"parent:{item}"]}
    c.tree = containment.Forest(c.initial)
    c.index = SimpleNamespace(functions={})
    gate = SimpleNamespace(source=10, target=11, rule={"guards": [["lock", [0], True]]})
    unlock = SimpleNamespace(
        source=10,
        target=10,
        commands=["unlock"],
        rule={"guards": [["access:7", [1], True]], "effects": {"lock": 0}},
    )
    boot = SimpleNamespace(
        source=0, target=10, rule={"effects": {"parent:2": 10}}, cost=1
    )
    report = {"pools": [{"parent": 2}]}
    assert access.landing(SimpleNamespace(arcs=[gate, boot]), report) == boot
    plan = access.Access(c, roads((10, 11), (11, 10), (10, 9), (9, 10)), [gate, unlock])
    assert access.credentials(plan, (10, 11)) == {7}
    access.provision(plan, boot, 2, {3}, 10)
    picks = [
        cmd.args[1]["item"]
        for _, cmd, _ in plan.steps
        if getattr(cmd, "func", None) is access.collect
    ]
    assert picks == [7, 3]
    assert plan.inventory == {3, 7}
    assert plan.steps[-1] == (10, "open item2", None)

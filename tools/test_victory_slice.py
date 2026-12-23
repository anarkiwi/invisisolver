"""Check binary-only slices against independent release-specific expectations."""

import json

import pytest

from tools import victory_slice


def reads(node):
    """Collect dominating reads by polarity, retaining disjunctions."""
    return {r["field"]: r for g in node["guards"] for r in g["reads"] if "in" in r}


@pytest.fixture(scope="module", name="planet")
def planet_report():
    """Analyze only the promotion output and compiled story."""
    with pytest.MonkeyPatch.context() as patch:
        output = []
        patch.setattr("builtins.print", output.append)
        victory_slice.main(["target/planetfall.z3", "78302"])
    return json.loads(output.pop())


def test_repairs(planet):
    """Check all three success guards and exclude the destructive writes."""
    sites = planet["sites"]
    goal = sites[planet["output"]]
    assert reads(goal)["input:0"]["in"] == [6]
    assert {
        r["field"]: r["writers"]
        for g in goal["guards"]
        for r in g["reads"]
        if r.get("not_in") == [0]
    } == {
        "global:55": ["75280:75409"],
        "global:59": ["74534:74650"],
        "global:117": ["71768:72022"],
    }
    board = reads(sites["74534:74650"])
    assert board["global:82"]["in"] == [46]
    assert board["global:200"]["in"] == [122]
    assert board["attribute:122:11"]["in"] == [1]
    assert board["global:127"]["in"] == [0]


def test_bedistor(planet):
    """Require an open undamaged cube, replacement, removal and pliers."""
    sites = planet["sites"]
    cube = sites["75280:75409"]
    assert cube["roots"] == ["property:176:14"]
    guards = reads(cube)
    assert guards["global:82"]["role"] == "direct"
    assert guards["global:82"]["in"] == [84]
    assert guards["global:200"]["role"] == "indirect"
    assert guards["global:200"]["in"] == [176]
    assert any(
        t["template"] == "put <direct> in <indirect>"
        for t in guards["global:123"]["templates"]["21"]
    )
    assert guards["attribute:176:14"]["in"] == [0]
    lid = guards["attribute:176:11"]
    assert (lid["initial"], lid["in"], lid["writers"]) == (0, [1], ["75280:75295"])
    assert reads(sites[lid["writers"][0]])["global:123"]["in"] == [78]
    (removal,) = [
        r for g in cube["guards"] for r in g["reads"] if r["field"] == "parent:71"
    ]
    assert removal["initial"] == 176 and removal["not_in"] == [176]
    (writer,) = removal["writers"]
    take = sites[writer]
    assert take["args"] == [{"word": 71}, {"word": 52}]
    assert take["roots"] == ["property:71:14"]
    assert reads(take)["global:123"]["in"] == [76]
    assert reads(take)["global:200"]["in"] == [129]


def test_chemical(planet):
    """Keep alternative actions, a countdown cycle and only true returns."""
    sites = planet["sites"]
    fluid = sites["71768:72022"]
    assert reads(fluid)["global:123"]["in"] == [130, 21]
    assert reads(fluid)["global:200"]["in"] == [112]
    assert "71768:71967" in reads(fluid)["global:187"]["writers"]
    dec = sites["71768:71967"]
    assert "71768:71967" in dec["data"][0]["writers"]
    assert planet["definitions"]["71768"][str(dec["args"][0]["ref"])]["op"] == "sub"
    (call,) = [r for g in fluid["guards"] for r in g["reads"] if "call_site" in r]
    assert sites[call["call_site"]]["args"][1] == {"word": 53}
    (result,) = call["writers"]
    assert sites[result]["args"] == [{"word": 1}]
    assert any(
        r.get("unresolved_selector")
        for g in sites[result]["guards"]
        for r in g["reads"]
    )


def test_bad_site():
    """Reject a routine address in place of an output."""
    with pytest.raises(ValueError, match="output instruction"):
        victory_slice.main(["target/zork1.z3", "43064"])


def test_compound_instruction():
    """A random draw and its global store share a PC but have distinct effects."""
    fn = {
        "effects": [
            {"pc": 10, "op": "random", "args": [{"word": 3}]},
            {"pc": 10, "op": {"store_global": 4}, "args": [{"result": 10}]},
        ],
        "exits": {},
        "guards": {},
    }
    analysis = victory_slice.Slice(
        {"functions": {"9": fn}, "grammar": {"forms": []}}, {}, {}
    )
    (store,) = analysis.demand(9, "global:4")["writers"]
    (draw,) = analysis.describe(store)["data"][0]["writers"]
    assert analysis.describe(draw)["op"] == "random"

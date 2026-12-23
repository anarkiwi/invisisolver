"""Check correlated command paths against V3 state and prompt observations."""

import json
from pathlib import Path

import pytest

from tools import (
    compose,
    compose_audit,
    dispatch,
    execute_ir,
    fidelity,
    panel,
    repair_study,
    transition_memory,
    world,
)

STORY = Path("target/planetfall.z3")
SOLVER = Path("target/release/invisisolver")


def test_bedistor():
    """An occupied socket or damaged cube blocks the repair."""
    data = STORY.read_bytes()
    fields = world.inventory(data)
    ir, _ = dispatch.expand(SOLVER, STORY, data, fields, ["--handlers", "--paths"])
    model = compose.Model(ir, fields)
    prompt = transition_memory.Memory(data, fields)
    boot = panel.trace_report(SOLVER, STORY, 1, ["wait"], ["--prompt-bytes"])["turns"][
        0
    ]
    for at, value in boot["bytes"]:
        prompt.data[at] = value
    prompt.write("global:0", 13)
    for args in [[52, 13], [84, 52], [129, 52]]:
        prompt.store("move", args)
    prompt.write("attribute:176:11", 1)

    def attempt():
        result = model.execute(prompt.data, 52, (21, 84, 176), boot["rng"])
        assert result["gap"] is None
        assert prompt.read("parent:84") == 52
        return result["values"]

    assert not attempt().get("global:55")
    prompt.store("remove", [71])
    values = attempt()
    assert values["global:55"] == values["attribute:84:16"] == 1
    assert values["parent:84"] == 176
    prompt.write("attribute:176:14", 1)
    assert not attempt().get("global:55")


def test_prompt(tmp_path, capsys):
    """Predict timed and computed effects before advancing the shared prompt."""
    commands = ["wait"] * 8 + ["in", "get into webbing"]
    row = {"solved": 1, "length": len(commands), "commands": commands}
    path = tmp_path / "report.json"
    path.write_text(json.dumps({"native": {"after": {"seed-1": row}}}), encoding="utf8")
    args = [str(STORY), str(path)]
    fidelity.main(args)
    reference = capsys.readouterr().out
    path.write_text(reference, encoding="utf8")
    compose_audit.main(args)
    turns = json.loads(capsys.readouterr().out)["seeds"]["1"]["turns"]
    assert turns[7]["main"]["exact"]
    door = turns[7]["main"]["paths"][0]
    assert door["values"]["attribute:182:11"] == 1 and door["events"]
    assert turns[8]["main"]["paths"][0]["values"]["parent:52"] == 167
    assert turns[9]["main"]["exact"]
    with pytest.raises(ValueError, match="story mismatch"):
        compose_audit.main(["target/zork1.z3", str(path)])


def test_words():
    """Signed remainders follow the dividend and branch streams can restart."""
    assert execute_ir.evaluate(None, "signed_div", [65529, 3]) == 65534
    assert execute_ir.evaluate(None, "signed_mod", [65529, 3]) == 65535
    with pytest.raises(NotImplementedError):
        execute_ir.evaluate(None, "signed_mod", [1, 0])
    stream = [1, 1, 0, 0]
    assert execute_ir.draw(stream, 100) == 47
    execute_ir.draw(stream, 65533)
    assert [execute_ir.draw(stream, 100) for _ in range(4)] == [1, 2, 3, 1]
    execute_ir.draw(stream, 0)
    assert stream == [1, 1, 0, 0]
    with pytest.raises(NotImplementedError):
        execute_ir.draw(None, 2)


def test_indirect():
    """Lift a missing routine on demand and verify its source identity."""
    from_source = (SOLVER, STORY, repair_study.digest(STORY))
    program = compose.Program({}, from_source)
    assert program[23312].fn["entry"] > 23312
    with pytest.raises(ValueError, match="story mismatch"):
        compose.Program({}, (SOLVER, STORY, "wrong"))[23312].continuation(0)
    with pytest.raises(NotImplementedError, match="opaque"):
        execute_ir.Execution(compose.Program({}, None), None).call(23312, [])

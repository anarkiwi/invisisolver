"""Test rooted dependency closure and independently verified reconstruction."""

import json

from tools import (
    plan_study,
    recursive_graph,
    recursive_replay,
    recursive_search,
    room_history,
)


def test_recursive_cycle():
    """A mutually recursive pair requires a seed even with a goal alternative."""
    x, y, z = [[k, [1], True] for k in "xyz"]
    rows = [
        {"guards": [x], "effects": {"y": 1}},
        {"guards": [y], "effects": {"x": 1}},
        {"guards": [z], "effects": {"x": 1}},
        {"guards": [x, ["x", [0], True]], "effects": {"z": 1}},
    ]
    graph = recursive_graph.Closure(dict.fromkeys("xyz", 0), rows).trace(
        [x], [y], [[x, z]]
    )
    assert graph["cycles"] == [[0, 1]]
    assert graph["unbound"] == [2]
    assert graph["roots"]["escape"] == [[0, 2]]
    assert graph["conditions"][0]["producers"] == [1, 2]
    seeded = recursive_graph.Closure({"x": 0, "y": 0, "z": 1}, rows).trace([x], [], [])
    assert not seeded["unsupported"]


def test_recursive_win(tmp_path, capsys):
    """Check the blind search separately from the surviving fixture assistance."""
    args = room_history.parser_for(__doc__).parse_args([])
    story, guide = plan_study.inputs(args.target, "planetfall")
    source = plan_study.invoke([args.solver, story, "--planetfall", guide, "1"])
    trace = room_history.replay(args, json.loads(source)["commands"])
    fixture = tmp_path / "steps.json"
    steps = [
        step
        for step in room_history.extract(trace, 113)
        if not (step[1] or "").startswith("eat ")
    ]
    fixture.write_text(json.dumps(steps), encoding="utf8")
    recursive_search.main(["78302", "--fixture", str(fixture)])
    report = json.loads(capsys.readouterr().out)
    assert report["search"]["status"] == "bounded"
    graph = report["dependencies"]
    assert not set(graph["roots"]["victory"]).intersection(graph["unsupported"])
    assert graph["unbound"]
    assisted = report["assisted"]
    assert assisted["before"]["literals"] == 93
    assert assisted["after"] == {"literals": 58, "events": 4, "tasks": 30}
    repairs = assisted["replay"]["safety"]
    assert [entry["pc"] for entry in repairs] == [38369, 38369]
    meals = [
        i
        for i, cmd in enumerate(assisted["replay"]["commands"], 1)
        if cmd.startswith("eat ")
    ]
    assert len(meals) == 2 and all(
        i < repair["turn"] for i, repair in zip(meals, repairs)
    )
    assert assisted["replay"]["changes"]["global:117"][-1][1]


def test_window_labels():
    """Erased inputs need no verb or object spelling to select their tasks."""
    request = recursive_replay.Request
    ride = (234, None, ["door", 1])
    retained = (35, "ride", None)
    work = [(234, "?", None), ride, ride, (50, "?", None), retained]
    assert list(recursive_replay.mask(work, {})) == [
        (234, request.RIDE, None),
        (234, request.RIDE, None),
        (50, request.PICKUP, None),
        retained,
    ]

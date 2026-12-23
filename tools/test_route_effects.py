"""Counterexamples for reverse travel and simultaneous actor displacement."""

from types import SimpleNamespace

from tools import plan_study, route_effects, route_ir


def test_regress():
    """Only a new visit distinguishes branches that merge at a visited room."""
    edges = {1: [(2, "n"), (3, "e")], 2: [(4, "u")], 3: [(4, "w")]}
    span = {"start": 1, "end": 4, "duration": 2, "offset": 8, "status": "ambiguous"}
    rooms = {1, 2, 3, 4}
    assert route_effects.regress(edges, span, rooms, rooms) == ("ambiguous", [])
    assert route_effects.regress(edges, span, {1}, rooms) == ("disconnected", [])
    fields = {f"attribute:{i}:7": {"initial": int(i != 3)} for i in rooms}
    steps = [(0, 8, 1, 3), (1, 9, 3, 4)]
    turns = [
        {"objects": []},
        {"objects": [{"id": 3, "set": [7], "cleared": []}]},
        {"objects": []},
    ]
    assert route_effects.refine(edges, fields, steps, turns, [span]) == {8: "e", 9: "w"}
    assert span["required"] == [3]
    turns[-1]["objects"] = [{"id": 2, "set": [], "cleared": [7]}]
    span["status"] = "ambiguous"
    assert not route_effects.refine(edges, fields, steps, turns, [span])


def test_parallel(monkeypatch):
    """Different conditions on parallel directions must remain distinct."""
    ir = {"grammar": {"directions": {"1": ["d"], "2": ["downhill"]}}}
    fields = {
        "property:1:1": {"initial": 2, "width": 1},
        "property:1:2": {"initial": 2, "width": 1},
    }
    monkeypatch.setattr(route_ir.world, "inventory", lambda _: fields)
    row = {"game": "demo", "guide_steps": [(0, 2, 1, 2)], "commands": ["d"]}
    turns = [{"objects": []}, {"objects": []}]
    moves, spans = route_ir.compile_routes(b"", ir, row, turns)
    assert moves == {2: "d"} and spans[0]["status"] == "parallel"
    fields["property:1:2"] = {"initial": 0x02110000, "width": 4}
    assert not route_ir.compile_routes(b"", ir, row, turns)[0]


def test_actors(monkeypatch):
    """Keep the addressed actor's later room despite concurrent travel."""
    names = {"1": "Bot", "2": "Drone", "4": "Lower Deck"}
    row = {
        "guide_steps": [(0, 8, 2, 1), (1, 9, 1, 2), (2, 10, 2, 1)],
        "commands": ["bot,go to hidden", "drone,wait", "bot,look"],
    }
    turns = [
        {"objects": []},
        {"objects": [{"id": 1, "parent": [6, 3]}]},
        {"objects": [{"id": 1, "parent": [3, 4]}, {"id": 2, "parent": [5, 7]}]},
        {"objects": []},
    ]
    lexicon = ({}, {4: ["deck"]}, {4: ["lower"]})
    monkeypatch.setattr(
        route_effects.producers, "object_vocabulary", lambda *_: lexicon
    )
    report = []
    assert route_effects.orders(b"", names, row, turns, report) == {
        8: "bot,go to lower deck"
    }
    assert report[0]["duration"] == 2
    turns[-1]["objects"] = [{"id": 1, "parent": [4, 8]}]
    assert not route_effects.orders(b"", names, row, turns, [])


def test_object_comparison(monkeypatch):
    """Preserve intermediate writes even when the endpoint matches."""

    def replay(_solver, _story, _seed, commands):
        return [{"objects": [{"id": i}]} for i in commands]

    monkeypatch.setattr(plan_study.panel, "replay_trace", replay)
    assert plan_study.object_digest(None, None, 1, [1, 2]) != plan_study.object_digest(
        None, None, 1, [3, 2]
    )


def test_protect_objects(monkeypatch):
    """A spelling change can pass while a changed intermediate move must fail."""

    def measure(_args, _plan, _solver, case, candidate):
        return {
            "solved": 1,
            "length": 2,
            "probes": 2,
            "commands_sha256": "u" if candidate else "up",
            "objects_sha256": "changed" if candidate and case[1] == 2 else "same",
        }

    monkeypatch.setattr(plan_study, "measure", measure)
    args = SimpleNamespace(objects=True, baseline_solver="ref", solver="test")
    cases = {"alias": ("demo", 1), "diverged": ("demo", 2)}
    before, after = plan_study.compare(args, {}, cases)
    rows = plan_study.pair_rows(before, after, plan_study.metrics(args))
    assert rows["alias"]["same_objects"] == [1, 1]
    assert rows["diverged"]["same_objects"] == [1, 0]
    report = plan_study.summarize(cases, before, after)
    assert report["summary"]["demo"]["identical"] == 0
    assert report["summary"]["demo"]["same_objects"] == 1
    assert set(report["differences"]) == {"diverged"}

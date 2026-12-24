"""Exercise actor scheduling against a renamed story and changing handler facts."""

import argparse
from pathlib import Path
import shutil

import networkx as nx
import pytest

from tools import location_ir, output_goal, story_actors, story_calls, story_win


@pytest.fixture(scope="module", name="lifted")
def actor_image(tmp_path_factory):
    """Lift an anonymous image with no release selector or prior command history."""
    story = tmp_path_factory.mktemp("actor") / "input.z3"
    shutil.copyfile("target/suspended.z3", story)
    args = argparse.Namespace(
        story=story,
        solver=Path("target/release/invisisolver"),
        vm=Path("/usr/games/dfrotz"),
        seed=2,
        limit=10000,
        wait_limit=16,
        ending="You successfully completed your task",
        require=["your ranking was 1."],
    )
    with pytest.raises(location_ir.ActorScopeError) as caught:
        location_ir.compile_story(args)
    exc = caught.value
    goal = output_goal.recover(args, exc.index, args.ending, exc.ir)
    return args, exc, story_calls.indexed(args, exc.index, goal)


def test_cooperative_replay(lifted):
    """A candidate must win in a separate interpreter with an independent seed."""
    args, exc, goal = lifted
    report = story_actors.solve(args, exc, goal)
    assert report["status"] == "candidate", report
    assert story_win.replay(args, report["commands"])
    assert list(args.story.parent.iterdir()) == [args.story]


def test_placement_changes(lifted):
    """An already fitted component needs neither extraction nor installation."""
    args, exc, goal = lifted
    world = story_actors.World(args, exc)
    (caller,) = goal["callers"]
    world.state["parent:70"] = 74
    world.state["child:74"] = 70
    world.state["parent:75"] = 0
    story_actors.compile_jobs(world, caller)
    graph = world.jobs
    assert nx.is_directed_acyclic_graph(graph)
    assignments = {
        k: j for j, job in graph.nodes.data("operation") for k in job.effects
    }
    assert "parent:70" not in assignments
    assert "parent:75" not in assignments
    assert nx.has_path(graph, assignments["parent:69"], assignments["global:174"])
    assert nx.has_path(graph, assignments["attribute:59:9"], assignments["global:175"])
    assert not nx.has_path(graph, assignments["global:174"], assignments["global:175"])


def test_unknown_guard(lifted):
    """An ungrounded transfer cannot certify a candidate."""
    args, exc, goal = lifted
    (caller,) = goal["callers"]
    altered = dict(caller, guards=[("global:174", [0], True)])
    blocked = story_actors.solve(args, exc, dict(goal, callers=[altered]))
    assert blocked["status"] == "unsupported movement actors"
    assert "commands" not in blocked

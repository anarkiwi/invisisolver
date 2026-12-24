"""Export partially ordered operator fixtures for the native regression planner."""

import argparse
import json
import hashlib
from pathlib import Path
import subprocess
from tempfile import NamedTemporaryFile

from tools.endings import PANEL, ZORK, PLANET, boundary, suffix
from tools.model import deltas
from tools.routes import append_move, route, topology
from tools.world import inventory


def story_parser(description):
    """Select the story and seeded native interpreter for a replay."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--seed", type=int, default=1)
    return parser


def trace_report(solver, story, seed, commands, options=()):
    """Verify the mainline trace while optionally recording isolated probes."""
    with NamedTemporaryFile(dir=story.parent, mode="w", encoding="utf8") as stream:
        stream.writelines(f"{cmd}\n" for cmd in commands)
        stream.flush()
        report = json.loads(
            subprocess.check_output(
                [
                    solver,
                    story,
                    "--ir",
                    "--trace-only",
                    f"--seed={seed}",
                    f"--trace={stream.name}",
                    *options,
                ],
                stderr=subprocess.PIPE,
            )
        )
    trace = report["trace"]
    turns = trace["turns"]
    if (
        report["story_sha256"] != hashlib.sha256(story.read_bytes()).hexdigest()
        or trace["seed"] != seed
        or trace["checks"]["mismatches"]
        or len(turns) != len(commands) + 1
        or any(t["command"] != cmd.strip() for t, cmd in zip(turns[1:], commands))
    ):
        raise ValueError("unverified prompt trace")
    return trace


def replay_trace(solver, story, seed, commands):
    """Check the native prompt sequence including boot without lifting routines."""
    return trace_report(solver, story, seed, commands)["turns"]


def changes(turn):
    """Keep only masked object fields represented by native action rules."""
    for key, before, after in deltas(turn):
        kind, obj, *rest = key.split(":")
        if kind == "parent":
            field, mask = 4, 255
        elif kind == "attribute":
            bit = int(rest[0])
            field, mask = bit // 8, 128 >> (bit % 8)
            before *= mask
            after *= mask
        else:
            continue
        yield {
            "object": int(obj),
            "field": field,
            "mask": mask,
            "before": before,
            "after": after,
        }


def order(steps):
    """Keep travel and opaque actions as barriers. Commute disjoint local writes."""
    barrier = []
    local = {}
    for index, rule in enumerate(steps):
        objects = {e["object"] for e in rule["changes"]}
        if rule["locations"] and objects and rule["locations"][0][0] not in objects:
            deps = {local[o] for o in objects if o in local}
            rule["requires"] = sorted(deps) or barrier
            local.update(dict.fromkeys(objects, index))
        else:
            rule["requires"] = sorted(set(local.values())) or barrier
            local.clear()
            barrier = [index]
    indices = sorted(range(len(steps)), key=lambda i: steps[i]["cmd"])
    ids = {old: i for i, old in enumerate(indices)}
    return [
        dict(steps[i], id=ids[i], requires=sorted(ids[j] for j in steps[i]["requires"]))
        for i in indices
    ]


def action(cmd, locations, effects, goal=False):
    """Construct a single prompt operator."""
    return {
        "cmd": cmd,
        "changes": effects,
        "locations": locations,
        "goal": goal,
        "duration": 1,
        "arrival": None,
    }


def expand(waypoints, actor, graph):
    """Ground each leg without any intermediate prompt observations."""
    for entry in waypoints:
        if "start" not in entry:
            yield entry
            continue
        for move in route(graph, entry["start"], entry["end"], entry["duration"]):
            effect = {
                "object": actor,
                "field": 4,
                "mask": 255,
                "before": move["from"],
                "after": move["to"],
            }
            yield action(move["cmd"], [[actor, move["from"]]], [effect])


def compile_model(ir, story, tail=None):
    """Discard the demonstrated ending and ground direct exits from story data."""
    actor = PANEL[ir["story_sha256"]][0]
    fields = inventory(story)
    state = {k: v["initial"] for k, v in fields.items()}
    graph = topology(fields, ir["grammar"]["directions"])
    steps = []
    generated = 0
    key = f"parent:{actor}"
    for turn in ir["trace"]["turns"]:
        here = state[key]
        state.update((k, v) for k, _, v in deltas(turn))
        if not turn["turn"]:
            continue
        if not tail and graph.has_edge(here, state[key]):
            generated += 1
            append_move(steps, here, state[key], turn)
        else:
            steps.append(action(turn["command"], [[actor, here]], list(changes(turn))))
        if boundary(ir["story_sha256"], state):
            break
    else:
        raise ValueError("missing ending boundary")
    waypoints = len(steps)
    steps = list(expand(steps, actor, graph))
    ending = suffix(ir, fields, state) if tail is None else tail
    steps.extend(
        action(cmd, [], [], i == len(ending) - 1) for i, cmd in enumerate(ending)
    )
    return {
        "story": list(story[2:4] + story[18:24] + story[28:30]),
        "seed": 1,
        "goal": PANEL[ir["story_sha256"]][1],
        "rules": order(steps),
        "diagnostics": {
            "static_moves": generated,
            "waypoints_and_actions": waypoints,
            "ending": ending,
            "prefix": len(steps) - len(ending),
        },
    }


def lift(solver, story, source):
    """Lift the selected roots even when training ends before those routines run."""
    game = hashlib.sha256(story.read_bytes()).hexdigest()
    roots = {ZORK: [43064], PLANET: [41402, 77584, 77566, 77612, 52104]}[game]
    ir = json.loads(
        subprocess.check_output(
            [
                solver,
                story,
                "--ir",
                "--handlers",
                *(f"--routine={r:x}" for r in roots),
                f"--trace={source}",
                "--seed=1",
            ]
        )
    )
    if ir["story_sha256"] != game or ir["trace"]["checks"]["mismatches"]:
        raise ValueError("unverified training trace")
    return ir


def solve(solver, story, fixture):
    """Run the planner on the serialized operators in a fresh process."""
    model = json.loads(fixture.read_text(encoding="utf8"))
    return json.loads(
        subprocess.check_output(
            [solver, story, "--regress", model["goal"], fixture, "1"]
        )
    )


def main(argv=None):
    """Build an unordered fixture or solve it in a fresh interpreter."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--train", type=Path)
    args = parser.parse_args(argv)
    if args.train:
        ir = lift(args.solver, args.story, args.train)
        model = compile_model(ir, args.story.read_bytes())
        args.fixture.write_text(json.dumps(model), encoding="utf8")
        print(json.dumps(model["diagnostics"]))
    else:
        print(json.dumps(solve(args.solver, args.story, args.fixture)))


if __name__ == "__main__":
    main()

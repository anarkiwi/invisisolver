"""Reconstruct Planetfall travel and event delays between assisted interactions."""

import argparse
import json
import sys
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from tools import (
    dispatch,
    endings,
    model,
    panel,
    puzzle_study,
    room_closure,
    room_map,
    victory_slice,
    world,
)

COMPASS = set("n s e w ne nw se sw u d".split())
EVENTS = (
    "attribute:182:11",
    "global:216",
    "attribute:224:11",
    "attribute:110:11",
    "attribute:76:11",
    "global:92",
    "global:45",
    "parent:31",
    "global:158",
    "global:11",
)


def event(turns):
    """Retain one event target from a run of waits without its duration."""
    for turn in reversed(turns):
        changes = {k: v for k, _, v in model.deltas(turn)}
        for key in EVENTS:
            if key in changes:
                return key, changes[key]
    raise ValueError("no event in wait span")


def extract(turns, destination):
    """Discard direction inputs, intermediate rooms and the entire lift sequence."""
    room = 0
    steps = []
    waits = []
    for turn in turns:
        if room == destination:
            break
        cmd = turn["command"]
        after = next((g["after"] for g in turn["globals"] if g["global"] == 0), room)
        if cmd == "wait":
            waits.append(turn)
        elif waits:
            steps.append((room, None, event(waits)))
            waits = []
        if cmd and cmd not in COMPASS and cmd != "wait":
            steps.append((room, cmd, None))
        room = after
    return steps


def itinerary(graph, source, dest, banned):
    """Plan through direction edges, excluding refuted transitions."""
    net = nx.DiGraph()
    for edge in graph["edges"]:
        a, b = edge["object"], edge["to"]
        if "directions" not in edge or net.has_edge(a, b):
            continue
        words = edge["directions"]
        cmd = next((w for w in words if w in COMPASS), words[0])
        if (a, cmd, b) in banned:
            continue
        net.add_edge(a, b, cmd=cmd)
    path = nx.shortest_path(net, source, dest)
    return [(net[a][b]["cmd"], b) for a, b in nx.utils.pairwise(path)]


def replay(args, commands):
    """Replay a whole prefix from boot without editing VM state."""
    return panel.replay_trace(
        args.solver, args.target / "planetfall.z3", args.seed, commands
    )


def current(turns):
    """Read the last observed room from the uninterrupted prefix."""
    return next(
        g["after"] for t in reversed(turns) for g in t["globals"] if g["global"] == 0
    )


def travel(args, graph, commands, dest, safety=None):
    """Validate predicted moves before committing them to the history."""
    prefix = replay(args, commands)
    if safety:
        safety.check(prefix)
    room = current(prefix)
    banned = set()
    while room != dest:
        route = itinerary(graph, room, dest, banned)
        turns = replay(args, commands + [c for c, _ in route])
        for (move, expected), turn in zip(route, turns[len(commands) + 1 :]):
            actual = next(
                (g["after"] for g in turn["globals"] if g["global"] == 0), room
            )
            if actual != expected:
                if safety:
                    safety.check(turns[: len(commands) + 2])
                failure = (len(commands), room, move, expected, actual)
                tqdm.write(f"rejected transition {failure}", file=sys.stderr)
                yield failure
                banned.add((room, move, expected))
                break
            commands.append(move)
            room = actual
        if safety:
            safety.check(turns[: len(commands) + 1])


def construct(args, graph, steps, safety=None):
    """Replan between groups of interactions sharing a location."""
    commands = []
    rejected = []
    checkpoints = {}
    previous = None
    for index, (dest, cmd, trigger) in enumerate(tqdm(steps, unit="interaction"), 1):
        if dest != previous:
            rejected.extend(travel(args, graph, commands, dest, safety))
        previous = dest
        checkpoints[len(commands)] = dest
        if trigger:
            turns = replay(args, commands + ["wait"] * args.horizon)
            for turn in turns[len(commands) + 1 :]:
                commands.append("wait")
                if any(
                    k == trigger[0] and v == trigger[1]
                    for k, _, v in model.deltas(turn)
                ):
                    break
            else:
                raise ValueError((len(commands), dest, trigger))
        if callable(cmd):
            commands.extend(cmd(args, commands))
        elif cmd:
            commands.append(cmd)
        if safety:
            safety.ends[len(commands)] = index
    if safety:
        safety.check(replay(args, commands))
    return commands, rejected, checkpoints


def confirm(args, commands, goal, target):
    """Retain every door transition and check the joint goal at arrival."""
    turns = replay(args, commands)
    flags = {g["field"] for g in goal["guards"] if g["field"].startswith("global:")}
    changes = {k: [] for k in flags | {"attribute:119:11", "global:174"}}
    for turn in turns:
        for key, _, value in model.deltas(turn):
            if key in changes:
                changes[key].append([turn["turn"], value])
    if current(turns) != target or not all(
        changes[k] and changes[k][-1][1] for k in flags
    ):
        raise ValueError("joint goal missing")
    if not puzzle_study.ending(args, "planetfall", args.seed, commands):
        raise ValueError("unconfirmed ending")
    return changes


def lift(args):
    """Resolve the labelled output and its entrance."""
    story = args.target / "planetfall.z3"
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        args.solver, story, data, fields, ["--handlers"], paired=True
    )
    if ir["story_sha256"] != endings.PLANET:
        raise ValueError("wrong story")
    graph = room_map.compile_graph(ir, roots, fields)
    goal, _ = room_closure.terminal(victory_slice.Slice(ir, roots, fields), ir, 78302)
    if not goal["equivalent"]:
        raise ValueError("unverified goal")
    target = int(goal["roots"][0].split(":")[1])
    (origin,) = {e["object"] for e in graph["edges"] if e["to"] == target}
    return fields, ir, graph, goal, target, origin


def solve(args):
    """Use only the extracted interaction sequence during reconstruction."""
    return reconstruct(
        args, lift(args), json.loads(args.fixture.read_text(encoding="utf8"))
    )


def reconstruct(args, lifted, steps):
    """Check each interaction location and replay the complete candidate."""
    fields, ir, graph, goal, target, origin = lifted
    commands, rejected, checkpoints = construct(
        args, graph, steps + [(origin, None, None)]
    )
    state = {k: v["initial"] for k, v in fields.items()}
    for turn in replay(args, commands):
        state.update((k, v) for k, _, v in model.deltas(turn))
        if checkpoints.get(turn["turn"], state["global:0"]) != state["global:0"]:
            raise ValueError(("wrong interaction room", turn["turn"]))
    if not endings.boundary(endings.PLANET, state):
        raise ValueError("unmet lift preconditions")
    commands.extend(endings.suffix(ir, fields, state))
    return {
        "commands": commands,
        "rejected": rejected,
        "seed": args.seed,
        "goal": goal,
        "changes": confirm(args, commands, goal, target),
    }


def parser_for(description):
    """Share replay and planning bounds across Planetfall experiments."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--horizon", type=int, default=16)
    return parser


def main(argv=None):
    """Separate fixture extraction from reconstruction."""
    parser = parser_for(__doc__)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--extract", type=Path)
    args = parser.parse_args(argv)
    if args.extract:
        turns = replay(args, args.extract.read_text(encoding="utf8").splitlines())
        args.fixture.write_text(json.dumps(extract(turns, 113)), encoding="utf8")
    else:
        print(json.dumps(solve(args)))


if __name__ == "__main__":
    main()

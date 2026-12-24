"""Compare frozen story-only maps to independent prompt transitions."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from tqdm import tqdm

from tools import execute_ir, fidelity_forks, model, panel, plan_study, room_map, world

ROBOTS = (144, 146, 149, 152, 155, 158)


def holds(test, state):
    """Evaluate only predicates whose operands resolve at this prompt."""
    key = test.get("field")
    if key not in state or test.get("parser"):
        return None
    args = [test.get("direction", state[key]), *test["values"]]
    if test["op"] == "inside":
        value = args[0] == args[1]
    else:
        value = execute_ir.evaluate(None, test["op"], args)
    return bool(value) == test["truth"]


def status(edge, state):
    """Classify one guarded alternative, keeping incomplete tests explicit."""
    values = [holds(t, state) for t in edge["guards"]]
    if False in values:
        return "blocked"
    if None in values or (not values and edge["kind"] != "property"):
        return "unknown"
    return "pass" if values else "plain"


def observed(turns, fields, actors):
    """Stream pre-command state and prompt-to-prompt room changes."""
    state = {k: v["initial"] for k, v in fields.items()}
    for turn in turns:
        changes = {k: v for k, _, v in model.deltas(turn)}
        moves = [
            (state[k], changes[k])
            for k in actors
            if k in changes and state[k] != changes[k]
        ]
        if turn["turn"]:
            yield state, moves, turn
        state.update(changes)


def classify(edges, state):
    """A matching alternative suffices for positive coverage."""
    outcomes = {status(e, state) for e in edges}
    return next(
        (k for k in ("plain", "pass", "unknown", "blocked") if k in outcomes), "missing"
    )


def measure(graph, turns, fields, actors):
    """Count directed pair coverage separately from guard agreement."""
    edges = defaultdict(list)
    for edge in graph["edges"]:
        edges[edge["object"], edge["to"]].append(edge)
    counts = Counter()
    visited = set()
    pairs = set()
    failures = []
    for state, moves, turn in observed(turns, fields, actors):
        visited.update(state[a] for a in actors)
        for pair in moves:
            pairs.add(pair)
            visited.update(pair)
            verdict = classify(edges.get(pair, []), state)
            counts[verdict] += 1
            if verdict not in ("plain", "pass"):
                failures.append({"turn": turn["turn"], "pair": pair, "reason": verdict})
    return {
        "rooms": len(graph["rooms"]),
        "visited": len(visited),
        "unmapped": sorted(visited - set(map(int, graph["rooms"]))),
        "pairs": len(pairs),
        "covered": len(pairs.intersection(edges)),
        "moves": sum(counts.values()),
        "outcomes": counts,
        "failures": failures,
    }


def blocked_probes(graph, turns, fields):
    """Select one predicted closed direction per prompt, excluding ambiguous exits."""
    by_room = defaultdict(lambda: defaultdict(list))
    for edge in graph["edges"]:
        for direction in edge.get("directions", []):
            by_room[edge["object"]][direction].append(edge)
    for state, _, _ in observed(turns, fields, ["global:0"]):
        room = state["global:0"]
        yield next(
            (
                cmd
                for cmd, edges in by_room[room].items()
                if all(status(e, state) == "blocked" for e in edges)
            ),
            None,
        )


def audit(args, game, graph):
    """Use a guided replay only after the static graph has been constructed."""
    story, guide = plan_study.inputs(args.target, game)
    row = json.loads(
        plan_study.invoke([args.solver, story, "--" + game, guide, str(args.seed)])
    )
    if graph["story_sha256"] != row["story_sha256"]:
        raise ValueError("story mismatch")
    commands = row["commands"]
    turns = panel.replay_trace(args.solver, story, args.seed, commands)
    fields = world.inventory(story.read_bytes())
    actors = [f"parent:{i}" for i in ROBOTS] if game == "suspended" else ["global:0"]
    report = measure(graph, turns, fields, actors)
    if game != "suspended":
        choices = list(blocked_probes(graph, turns, fields))
        forks = fidelity_forks.forks(
            args.solver, story, args.seed, commands, [c or "look" for c in choices]
        )
        tested = [f for c, f in zip(choices, forks) if c]
        report["predicted_blocked"] = len(tested)
        report["changed_room"] = [
            f["turn"]
            for f in tested
            if any(k == "global:0" and b != a for k, b, a in model.deltas(f))
        ]
    return report


def main(argv=None):
    """Write private graph and DOT files, then measure seed-specific coverage."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--seed", type=int, default=1)
    args = parser.parse_args(argv)
    args.output.mkdir(parents=True, exist_ok=True, mode=0o700)
    reports = {}
    for game in tqdm(plan_study.ENDINGS, unit="story"):
        graph = room_map.extract(args.target / f"{game}.z3", args.solver)
        (args.output / f"{game}.json").write_text(json.dumps(graph), encoding="utf8")
        (args.output / f"{game}.dot").write_text(
            "\n".join(room_map.dot(graph)), encoding="utf8"
        )
        reports[game] = audit(args, game, graph)
    print(json.dumps(reports))


if __name__ == "__main__":
    main()

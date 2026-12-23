"""Replace uniquely determined timed journeys in guided plans with binary exits."""

import argparse
from collections import defaultdict
import json
from pathlib import Path

from tqdm import tqdm

from tools import model, panel, plan_study, route_effects, world


def recover(edges, start, end, duration):
    """Resolve a timed path without imposing any room effects."""
    return route_effects.regress(
        edges, {"start": start, "end": end, "duration": duration}
    )


def segments(row, directions, edges):
    """Project consecutive successful direction inputs onto timed endpoints."""
    words = {w for names in directions.values() for w in names}
    spans = []
    previous = None
    for turn, index, src, dest in row["guide_steps"]:
        cmd = row["commands"][turn].removeprefix("go ")
        if src == dest or cmd[:6] not in words:
            continue
        if not any(room == dest for room, _ in edges.get(src, ())):
            spans.append([src, dest, 1, index])
            previous = None
            continue
        if previous == (turn, index, src):
            spans[-1][1] = dest
            spans[-1][2] += 1
        else:
            spans.append([src, dest, 1, index])
        previous = turn + 1, index + 1, dest
    return spans


def topology(fields, directions, group=False):
    """Preserve parallel exits and prefer compass abbreviations over aliases."""
    compass = set("n s e w ne nw se sw u d".split())
    edges = defaultdict(set)
    parallel = defaultdict(list)
    for edge in model.exits(fields, directions):
        if edge.get("to"):
            names = edge["directions"]
            cmd = next((name for name in names if name in compass), names[0])
            key = (edge["object"], edge["to"], edge.get("door"), edge.get("condition"))
            parallel[key].append(cmd)
    for (src, dest, _, _), commands in parallel.items():
        if group:
            commands = [min(commands, key=lambda word: (len(word), word))]
        edges[src].update((dest, cmd) for cmd in commands)
    return edges


def replacements(edges, spans):
    """Only erase disjoint source intervals with one static path."""
    used = set()
    repeated = set()
    for _, _, length, offset in spans:
        positions = range(offset, offset + length)
        repeated.update(used.intersection(positions))
        used.update(positions)
    changes = {}
    report = []
    for src, dest, length, offset in spans:
        status, commands = recover(edges, src, dest, length)
        if repeated.intersection(range(offset, offset + length)):
            status = "repeated"
        if status == "unique":
            changes.update(enumerate(commands, offset))
        report.append(
            {
                "start": src,
                "end": dest,
                "duration": length,
                "offset": offset,
                "status": status,
            }
        )
    return changes, report


def rewrite(value, changes):
    """Split guide slices around synthesized commands, preserving every guard."""
    if isinstance(value, dict):
        return {key: rewrite(v, changes) for key, v in value.items()}
    if not isinstance(value, list):
        return value
    result = []
    for item in value:
        if not isinstance(item, dict) or not item.keys() & {"route", "guarded"}:
            result.append(rewrite(item, changes))
            continue
        (kind,) = item
        start, end, *guard = item[kind]
        for index in range(start, end):
            if index not in changes:
                continue
            if start < index:
                result.append({kind: [start, index, *guard]})
            result.append({"command": changes[index]})
            if guard:
                result.append({"require": [*guard, "generated move failed"]})
            start = index + 1
        if start < end:
            result.append({kind: [start, end, *guard]})
    return result


def generate(solver, root, game, output, effects=False):
    """Compile once on seed one. No later seed or replay participates in selection."""
    story, guide = plan_study.inputs(root, game)
    base = [solver, story, "--" + game, guide]
    plan = json.loads(plan_study.invoke([*base, "--show-plan"]))
    row = json.loads(plan_study.invoke([*base, "1"]))
    ir = json.loads(plan_study.invoke([solver, story, "--ir", "--handlers"]))
    turns = panel.replay_trace(solver, story, 1, row["commands"]) if effects else None
    changes, report = compile_routes(story.read_bytes(), ir, row, turns)
    path = output / (game + ".json")
    path.write_text(json.dumps(rewrite(plan, changes)), encoding="utf8")
    return {
        "removed": len(changes),
        "retained": row["plan_stats"]["retained_commands"] - len(changes),
        "spans": report,
    }


def compile_routes(data, ir, row, turns):
    """Separate timed paths, guarded exit aliases and observed object effects."""
    directions = ir["grammar"]["directions"]
    fields = world.inventory(data)
    edges = topology(fields, directions)
    spans = segments(row, directions, edges)
    changes, report = replacements(edges, spans)
    if turns is not None:
        grouped = topology(fields, directions, group=True)
        aliases, other = replacements(grouped, spans)
        for span, alt in zip(report, other, strict=True):
            if span["status"] == "ambiguous" and alt["status"] == "unique":
                span["status"] = "parallel"
        changes.update(aliases)
        changes.update(
            route_effects.refine(grouped, fields, row["guide_steps"], turns, report)
        )
        if row["game"] == "suspended":
            changes.update(
                route_effects.orders(data, ir["objects"], row, turns, report)
            )
    return changes, report


def main():
    """Write replacement plans and their endpoint audit into a fresh directory."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--target", type=Path, default=Path("target"))
    parser.add_argument("--effects", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, mode=0o700)
    report = {
        game: generate(args.solver, args.target, game, args.output, args.effects)
        for game in tqdm(plan_study.ENDINGS)
    }
    (args.output / "audit.json").write_text(
        json.dumps(report, indent=2), encoding="utf8"
    )


if __name__ == "__main__":
    main()

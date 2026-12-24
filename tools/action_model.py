"""Compile story-only action schemas and ground candidate writes for a command."""

import argparse
import json
from pathlib import Path
from collections import defaultdict

import networkx as nx

from tools import action_sites, bindings, dispatch, model
from tools.world import inventory


def movement_calls(functions, owner, rooms):
    """Recognize a room callback passing a room constant to a move helper."""
    for call in functions.get(str(owner), {}).get("effects", ()):
        if call["op"] != "call":
            continue
        dest, *args = call["args"]
        routine = 2 * dest.get("word", 0)
        for move in functions.get(str(routine), {}).get("effects", ()):
            if move["op"] != "move":
                continue
            obj, target = move["args"]
            index = target.get("input", len(args))
            if index < len(args) and args[index].get("word") in rooms:
                yield {
                    "owner": owner,
                    "call": call["pc"],
                    "move": move["pc"],
                    "object": obj,
                    "to": args[index]["word"],
                }


def _callbacks(ir, roots, exits):
    directions = ir["grammar"]["directions"]
    rooms = {r["object"] for r in exits.values()}
    rooms.update(r["to"] for r in exits.values() if r.get("to"))
    redirects = defaultdict(list)
    callbacks = defaultdict(list)
    for owner, labels in roots.items():
        for label in labels:
            if label.startswith("property:"):
                _, obj, prop = label.split(":")
                if prop in directions:
                    continue
                callbacks[int(obj)].append(owner)
                if int(obj) in rooms:
                    redirects[int(obj)].extend(
                        movement_calls(ir["functions"], owner, rooms)
                    )
    for row in exits.values():
        if options := redirects.get(row.get("to")):
            row["redirects"] = options
    return callbacks


def compile_model(story, solver):
    """Keep alternative writes separate, including their path conditions."""
    data = story.read_bytes()
    fields = inventory(data)
    ir, roots = dispatch.expand(solver, story, data, fields, ["--handlers"])
    exits = {r["field"]: r for r in model.exits(fields, ir["grammar"]["directions"])}
    callbacks = _callbacks(ir, roots, exits)
    owners = {pc for group in callbacks.values() for pc in group}
    return bindings.compile_index(story, ir), {
        "story_sha256": ir["story_sha256"],
        "handlers": {
            str(k): v for k, v in action_sites.compile_sites(ir, owners).items()
        },
        "callbacks": {str(k): v for k, v in callbacks.items()},
        "forms": ir["grammar"]["forms"],
        "objects": ir["objects"],
        "exchanges": action_sites.exchanges(ir, callbacks),
        "exits": exits,
        "events": ir["event_rules"],
        "registered": sorted(
            owner
            for owner, labels in roots.items()
            if any(label.startswith("callback:") for label in labels)
        ),
    }


def ground(site, roles):
    """Bind a parameterized object update and its extracted guards."""

    def resolve(term):
        return roles.get(term) if isinstance(term, str) else term

    obj = resolve(site["object"])
    value = resolve(site["value"])
    if obj is None or value is None:
        return None
    effect = (
        [obj, "parent", value]
        if site["op"] in ("move", "remove")
        else [obj, value, int(site["op"] == "set_attribute")]
    )
    guards = [[resolve(o), f, resolve(v)] for o, f, v in site["guards"]]
    if any(None in g for g in guards):
        return None
    return dict(site, effect=effect, guards=guards)


def _arrival(schema, roles):
    room, target = roles["room"], roles["direct"]
    if not room or roles["template"] != "go to <direct>" or room == target:
        return None
    graph = nx.DiGraph(
        (r["object"], r["to"]) for r in schema["exits"].values() if r.get("to")
    )
    if target not in graph:
        return None
    lengths = nx.single_source_shortest_path_length(graph.reverse(copy=False), target)
    if room not in lengths:
        return None
    return {
        "actor": roles["actor"],
        "room": target,
        "duration": lengths[room],
        "first": sorted(n for n in graph[room] if lengths.get(n) == lengths[room] - 1),
    }


def writes_for(schema, roles):
    """Instantiate the grammar handler or exit for an action binding."""
    direction = roles["direction"]
    if direction is None:
        sites = schema["handlers"].get(str(roles["routine"]), ())
        return [w for site in sites if (w := ground(site, roles))]
    room, actor = roles["room"], roles["actor"]
    key = f"property:{room}:{direction}"
    row = schema["exits"].get(key, {})
    if not row.get("to") or "condition" in row or "door" in row:
        return []
    return [
        {
            "exit": key,
            "effect": [actor, "parent", row["to"]],
            "guards": [[actor, "parent", room]],
            "duration": 1,
            "redirects": row.get("redirects", []),
        }
    ]


def predict(compiled, command, locations):
    """Resolve lexical alternatives without selecting on observed effects."""
    index, schema = compiled
    context = dict(locations)
    for parse in bindings.parse(index, command):
        actor = parse["actor"]
        if actor is None and len(context) == 1:
            actor = next(iter(context), None)
        room = context.get(actor)
        roles = dict(parse, actor=actor, room=room)
        writes = writes_for(schema, roles)
        overrides = []
        for owner in schema["callbacks"].get(str(roles["direct"]), ()):
            for site in schema["handlers"][str(owner)]:
                if (w := ground(site, roles)) and w["effect"][0] == roles["direct"]:
                    overrides.append(w)
        yield dict(
            roles, writes=writes, arrival=_arrival(schema, roles), overrides=overrides
        )


def main(argv=None):
    """Query a command, optionally regressing a requested object fact."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--command")
    parser.add_argument(
        "--location", nargs=2, type=int, action="append", metavar=("ACTOR", "ROOM")
    )
    parser.add_argument(
        "--goal",
        type=json.loads,
        help='JSON triple [object, "parent" or attribute bit, value]',
    )
    args = parser.parse_args(argv)
    if not args.command and (args.goal is not None or args.location):
        parser.error("a query requires --command")
    compiled = compile_model(args.story, args.solver)
    result = compiled[1]
    if args.command:
        result = list(predict(compiled, args.command, args.location or []))
        if args.goal is not None:
            for row in result:
                for key in ("writes", "overrides"):
                    row[key] = [w for w in row[key] if w["effect"] == args.goal]
            result = [r for r in result if r["writes"] or r["overrides"]]
    print(json.dumps(result))


if __name__ == "__main__":
    main()

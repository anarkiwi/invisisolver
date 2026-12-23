"""Regress observed arrival effects and actor location guards through travel."""

from collections import defaultdict

from tools import producers


def regress(edges, span, before=frozenset(), after=None):
    """Count paths backward, merging suffixes with identical outstanding visits."""
    incoming = defaultdict(list)
    for src, exits in edges.items():
        for dest, cmd in exits:
            if after is None or dest in after:
                incoming[dest].append((src, cmd))
    required = frozenset() if after is None else frozenset(after - before)
    return _walk(incoming, span, required)


def _walk(incoming, span, required):
    layers = [{(span["end"], required): (1, None)}]
    for remaining in reversed(range(span["duration"])):
        layer = {}
        for key, (count, _) in layers[-1].items():
            dest, needs = key
            left = needs - {dest}
            if len(left) > remaining:
                continue
            for src, cmd in incoming[dest]:
                state = src, left
                layer[state] = (2 if state in layer else count, (cmd, key))
        layers.append(layer)
    key = span["start"], frozenset()
    count = layers[-1].get(key, (0,))[0]
    if count != 1:
        return "ambiguous" if count else "disconnected", []
    return "unique", _path(layers, key)


def _path(layers, key):
    commands = []
    for layer in reversed(layers[1:]):
        cmd, key = layer[key][1]
        commands.append(cmd)
    return commands


def snapshots(fields, turns, rooms, bit):
    """Materialize only the room flag consumed at the next plan boundary."""
    active = {i for i in rooms if fields[f"attribute:{i}:{bit}"]["initial"]}
    result = []
    for turn in turns:
        for obj in turn["objects"]:
            if obj["id"] in rooms:
                if bit in obj["set"]:
                    active.add(obj["id"])
                if bit in obj["cleared"]:
                    active.discard(obj["id"])
        result.append(frozenset(active))
    return result


def refine(edges, fields, steps, turns, report):
    """Infer a shared arrival flag from nonempty destination writes."""
    sets = [
        set(o["set"])
        for i, _, src, dest in steps
        if src != dest
        for o in turns[i + 1]["objects"]
        if o["id"] == dest and o["set"]
    ]
    flags = set.intersection(*sets) if sets else set()
    if len(flags) != 1:
        return {}
    bit = flags.pop()
    return _apply(
        edges,
        steps,
        report,
        bit,
        snapshots(
            fields,
            turns,
            set(edges) | {d for exits in edges.values() for d, _ in exits},
            bit,
        ),
    )


def _apply(edges, steps, report, bit, states):
    starts = {index: i for i, index, _, _ in steps}
    changes = {}
    for span in report:
        if span["status"] != "ambiguous":
            continue
        start = starts[span["offset"]]
        before, after = states[start], states[start + span["duration"]]
        if not before <= after:
            continue
        _, commands = regress(edges, span, before, after)
        if commands:
            span.update(
                status="effects", attribute=bit, required=sorted(after - before)
            )
            changes.update(enumerate(commands, span["offset"]))
    return changes


def phrase(names, lexicon, dest):
    """Render a room using only label words present in its object vocabulary."""
    _, nouns, modifiers = lexicon
    words = names[str(dest)].lower().split()
    keys = set(nouns.get(dest, ())) | set(modifiers.get(dest, ()))
    if not any(w[:6] in nouns.get(dest, ()) for w in words):
        return None
    return " ".join(w for w in words if w[:6] in keys)


def arrivals(turns, steps):
    """Regress the next addressed prompt's location over concurrent parent writes."""
    parents = {
        (t, o["id"]): o["parent"][1]
        for t, turn in enumerate(turns[1:])
        for o in turn["objects"]
        if "parent" in o
    }
    following = {}
    for i, offset, _, actor in reversed(steps):
        end = following.get(actor)
        following[actor] = i
        if end is None or (i, actor) not in parents:
            continue
        moves = [parents[t, actor] for t in range(i, end) if (t, actor) in parents]
        if (end, actor) not in parents:
            yield offset, actor, moves[-1], len(moves)


def orders(data, names, row, turns, report):
    """Generate addressed room orders from the actor and its later location."""
    lexicon = producers.object_vocabulary(data, tuple(names.items()))
    changes = {}
    commands = {index: row["commands"][t] for t, index, _, _ in row["guide_steps"]}
    for offset, actor, dest, duration in arrivals(turns, row["guide_steps"]):
        cmd = _order(commands[offset], names, lexicon, actor, dest)
        if not cmd:
            continue
        changes[offset] = cmd
        report.append(
            {
                "actor": actor,
                "end": dest,
                "duration": duration,
                "offset": offset,
                "status": "actor",
            }
        )
    return changes


def _order(command, names, lexicon, actor, dest):
    prefix, sep, body = command.rpartition(",")
    if not body.startswith("go to "):
        return None
    room = phrase(names, lexicon, dest)
    if not room:
        return None
    address = names[str(actor)].lower() + sep if prefix else ""
    return address + "go to " + room

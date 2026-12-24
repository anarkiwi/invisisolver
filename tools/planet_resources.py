"""Reconstruct Planetfall resource dependencies inside an assisted itinerary."""

import json
from functools import partial
from pathlib import Path

from tools import model, planet_shuttle, room_history

CARD = ("parent:201", 240)
BEDISTOR = ("parent:84", 52)
BOARD = ("parent:46", 52)
FLOYD = ("parent:31", 115)
COURSE = ("global:55", 1)
DEFENSE = ("global:59", 1)
DOOR = ("attribute:119:11", 1)
LIGHT = ("global:92", 1)
ARRIVAL = ("global:3", 0)

# A producer's inputs must still hold at the command prompt.
PRODUCERS = {
    CARD: (126, "put shuttle card into pocket", [("attribute:69:11", 1)]),
    ("attribute:69:11", 1): (126, "open desk", []),
    BEDISTOR: (85, "take bedistor", []),
    ARRIVAL: (103, None, [CARD]),
    COURSE: (13, "drop good bedist d cube", [BEDISTOR, ("parent:71", 52)]),
    ("parent:71", 52): (
        13,
        "take fused bedistor with pliers",
        [("attribute:176:11", 1), ("parent:129", 52)],
    ),
    ("attribute:176:11", 1): (13, "open lid", []),
    DEFENSE: (131, "drop shiny board d panel", [BOARD, ("parent:198", 0)]),
    ("parent:198", 0): (131, "take second board", [("attribute:122:11", 1)]),
    ("attribute:122:11", 1): (131, "open panel", []),
    BOARD: (115, "floyd, get shiny fromitz board", [("attribute:46:19", 0), FLOYD]),
    ("attribute:46:19", 0): (115, "floyd, go n", [FLOYD]),
    FLOYD: (115, "wait", []),
    DOOR: (137, "fire laser at speck", []),
    LIGHT: (105, "wait", [DEFENSE]),
}


def state_after(fields, turns):
    """Fold prompt deltas over the initial image."""
    state = {k: f["initial"] for k, f in fields.items()}
    for turn in turns:
        state.update((k, v) for k, _, v in model.deltas(turn))
    return state


def achieve(goal, lifted, args, prefix):
    """Commit only commands that establish the requested fact in this history."""
    room, command, needs = PRODUCERS[goal]
    state = state_after(lifted[0], room_history.replay(args, prefix))
    if state[goal[0]] == goal[1]:
        return []
    missing = [pair for pair in needs if state[pair[0]] != pair[1]]
    if missing or state["global:0"] != room:
        raise ValueError(("unmet resource prerequisites", room, goal, missing))
    if goal == ARRIVAL:
        return planet_shuttle.cross(args, prefix, lifted[1])
    limit = args.horizon if goal in (FLOYD, DOOR, LIGHT) else 1
    for count in range(1, limit + 1):
        attempt = [command] * count
        turn = room_history.replay(args, prefix + attempt)[-1]
        if any((k, v) == goal for k, _, v in model.deltas(turn)):
            return attempt
    raise ValueError(("resource not established", room, goal))


def strip(steps):
    """Keep pickup windows and cleanup, replacing interactions with goals."""
    result = []
    seen = set()
    windows = {126: CARD, 85: BEDISTOR, 103: ARRIVAL, 13: COURSE, 131: DEFENSE}
    cleanup = {103: "drop shuttle card", 13: "close cube", 131: "close panel"}
    for room, command, event in steps:
        if room == 115:
            continue
        if room in cleanup and command == cleanup[room]:
            windows.pop(room, None)
        goal = windows.get(room)
        if room == 137 and command == "fire laser at speck":
            goal = DOOR
        if goal:
            if goal not in seen:
                result.append((room, None, goal))
                seen.add(goal)
        else:
            result.append((room, command, event))
    return result


def expand(steps, lifted):
    """Order producers by prerequisites, retaining pickup windows before travel."""
    scheduled = set()
    result = []

    def require(goal):
        if goal in scheduled or goal not in PRODUCERS:
            return
        room, _, needs = PRODUCERS[goal]
        for need in needs:
            require(need)
        result.append((room, partial(achieve, goal, lifted), None))
        if goal != FLOYD:
            scheduled.add(goal)

    for room, command, event in steps:
        if room == 108 and command == "open bio-lab door":
            require(LIGHT)
        if event and tuple(event) in PRODUCERS:
            require(tuple(event))
        else:
            result.append((room, command, event))
    return result


def main(argv=None):
    """Replace guide segments and check a full replay in both interpreters."""
    parser = room_history.parser_for(__doc__)
    parser.add_argument("fixture", type=Path)
    args = parser.parse_args(argv)
    lifted = room_history.lift(args)
    steps = strip(json.loads(args.fixture.read_text(encoding="utf8")))
    print(json.dumps(room_history.reconstruct(args, lifted, expand(steps, lifted))))


if __name__ == "__main__":
    main()

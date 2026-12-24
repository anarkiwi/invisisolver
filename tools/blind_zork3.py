"""Plan Zork III release 25 using the story map, puzzle board and live VM."""

from collections import deque
from functools import lru_cache
from heapq import heappop, heappush
from struct import unpack_from

import networkx as nx
from tqdm import tqdm

from tools import model, panel, room_map, world

DIRECTIONS = {-6: "north", 6: "south", 1: "east", -1: "west"}
BOOK = 22
LEFT = sum(1 << i for i in range(1, 37, 6))
RIGHT = LEFT << 5


def adjacent(cell, step):
    """Cardinal neighbors on the six by six Royal Puzzle board."""
    if (
        not 1 <= cell + step <= 36
        or abs(step) == 1
        and (cell - 1) // 6 != (cell + step - 1) // 6
    ):
        return None
    return cell + step


@lru_cache(None)
def neighbors(cell):
    """Include the square beyond each possible push."""
    return [
        (step, dst, adjacent(dst, step))
        for step in DIRECTIONS
        if (dst := adjacent(cell, step))
    ]


def reachable(cell, occupied):
    """Collapse walking into equivalence classes between pushes."""
    region = 1 << cell
    open_cells = ((1 << 37) - 2) & ~occupied
    while True:
        expanded = (
            region
            | (region << 6)
            | (region >> 6)
            | ((region & ~LEFT) >> 1)
            | ((region & ~RIGHT) << 1)
        ) & open_cells
        if expanded == region:
            break
        region = expanded
    return region


def ladder_cost(rock):
    """Relax other sliding walls to obtain a lower bound on ladder pushes."""
    distance = {2: 0}
    lanes = {2: 1 << 2}
    queue = deque(distance)
    while queue:
        dest = queue.popleft()
        for _, src, stance in neighbors(dest):
            if (
                src > 6
                and stance
                and src not in distance
                and not rock & ((1 << src) | (1 << stance))
            ):
                distance[src] = distance[dest] + 1
                lanes[src] = lanes[dest] | (1 << dest) | (1 << stance)
                queue.append(src)
    return distance, lanes


def successors(state, rock, distance):
    """Generate pushes with a reachable stance and an unfrozen ladder."""
    walls, ladder, region, book = state
    todo = walls
    while todo:
        bit = todo & -todo
        todo -= bit
        src = bit.bit_length() - 1
        for step, dst, _ in neighbors(src):
            stance = adjacent(src, -step)
            if not stance or not region & (1 << stance) or (walls | rock) & (1 << dst):
                continue
            moved = dst if ladder == src else ladder
            if moved not in distance or dst == 1:
                continue
            after = (walls ^ bit) | (1 << dst)
            yield (
                after,
                moved,
                reachable(src, rock | after),
                book or src == BOOK,
            ), stance, step


def backtrack(previous, state):
    """Reconstruct pushes without including equivalent free walks."""
    result = []
    while previous[state]:
        state, stance, step = previous[state]
        result.append((stance, step))
    return result[::-1]


def pushes(board, start):
    """Prefer boards with fewer obstructions along the ladder's relaxed path."""
    rock = sum(1 << i for i, v in enumerate(board) if v > 0)
    walls = sum(1 << i for i, v in enumerate(board) if v < 0)
    distance, lanes = ladder_cost(rock)
    initial = (walls, board.index(-2), reachable(start, walls | rock), False)
    previous = {initial: None}
    queue = [(0, 0, 0, initial)]
    with tqdm(desc="Royal Puzzle", unit="board") as progress:
        while queue:
            _, _, cost, state = heappop(queue)
            progress.update()
            if state[3] and state[1] == 2 and state[2] & 2:
                return backtrack(previous, state)
            for nxt, stance, step in successors(state, rock, distance):
                if nxt not in previous:
                    previous[nxt] = (state, stance, step)
                    heappush(
                        queue,
                        (
                            (lanes[nxt[1]] & nxt[0]).bit_count(),
                            distance[nxt[1]],
                            cost + 1,
                            nxt,
                        ),
                    )
    raise ValueError("no reachable ladder and book")


def royal(data, table, start):
    """Read the board from dynamic memory and expand pushes to legal walks."""
    board = list(unpack_from(">37h", data, table))
    moves = pushes(board, start)
    graph = nx.Graph((i, n) for i in range(1, 37) for _, n, _ in neighbors(i))
    taken = False
    for stance, step in [*moves, (1, 0)]:
        walk = nx.shortest_path(
            graph.subgraph(i for i, v in enumerate(board) if v == 0), start, stance
        )
        for a, b in nx.utils.pairwise(walk):
            yield DIRECTIONS[b - a]
        if step:
            start = stance + step
            yield "press " + DIRECTIONS[step] + " wall"
            board[start + step], board[start] = board[start], 0
            if start == BOOK and not taken:
                taken = True
                yield "get book"
    yield "up"


DOORS = {
    82: "wooden door",
    205: "stone door",
    183: "cell door",
    222: "door",
    209: "bronze door",
}
EQUIPMENT = {59, 148, 90, 213, 111, 77, 13}


class Run:
    """Validate decisions at native prompts and retain the successful branch."""

    def __init__(self, story, solver, seed):
        self.story = story
        self.solver = solver
        self.seed = seed
        self.data = story.read_bytes()
        self.graph = nx.DiGraph()
        for edge in room_map.extract(story, solver)["edges"]:
            a, b = edge["object"], edge["to"]
            if "directions" in edge and not self.graph.has_edge(a, b):
                self.graph.add_edge(
                    a, b, move=edge["directions"][0], door=edge.get("door")
                )
        self.state = {k: v["initial"] for k, v in world.inventory(self.data).items()}
        self.commands = []
        self.issue()

    def value(self, slot):
        """Read an observed global."""
        return self.state[f"global:{slot}"]

    def parent(self, obj):
        """Resolve object custody at this prompt."""
        return self.state[f"parent:{obj}"]

    def issue(self, *commands):
        """Advance through a block of actions."""
        prefix = self.commands + list(commands)
        turns = panel.replay_trace(self.solver, self.story, self.seed, prefix)
        for turn in turns[len(self.commands) + bool(self.commands) :]:
            self.state.update((k, v) for k, _, v in model.deltas(turn))
        self.commands = prefix
        if self.value(2) >= 1000:
            raise ValueError(("deadline", commands))

    def travel(self, target, push=False):
        """Bind moves and door operations from the lifted graph."""
        path = nx.shortest_path(
            self.graph,
            self.value(0),
            target,
            weight=lambda a, b, d: 1
            + bool(d["door"] and not self.state[f"attribute:{d['door']}:11"]),
        )
        actions = []
        for a, b in nx.utils.pairwise(path):
            edge = self.graph[a][b]
            door = edge["door"]
            if door and not self.state[f"attribute:{door}:11"]:
                actions.append("open " + DOORS[door])
            move = edge["move"]
            if push:
                move = "push golden machine " + {"e": "east", "s": "south"}[move]
            actions.append(move)
        if actions:
            self.issue(*actions)
        if self.value(0) != target:
            raise ValueError(("route", path, actions, self.value(0)))

    def wait(self, slot, value=1, action="wait"):
        """Synchronize with a callback's observed state."""
        while self.value(slot) != value:
            self.issue(action)

    def require(self, items):
        """Reject incomplete custody before a one-way transition."""
        missing = {i for i in items if self.parent(i) != 35}
        if missing:
            raise ValueError(("missing", missing, self.value(0)))


def dive(run, item, noun):
    """Recover a submerged object before the automatic surfacing."""
    run.issue("jump in lake", "d")
    if run.value(0) != 12:
        return False
    while run.value(0) == 12:
        run.issue("get " + noun)
    return run.value(0) == 184 and run.parent(item) == 35


def lake(run):
    """Route the torch through the vista and protect the southern crossing."""
    run.travel(102)
    run.issue("turn off lamp", "drop lamp")
    if not dive(run, 90, "amulet"):
        return False
    run.travel(run.parent(18))
    run.issue("get torch")
    for phase, action in [(2, "get can"), (3, "drop torch")]:
        run.wait(181, phase)
        run.issue("touch table", action, "wait")
    run.travel(140)
    if not dive(run, 195, "can") or not run.value(66):
        return False
    run.travel(177)
    run.issue("spray repellant on myself")
    run.travel(run.parent(13))
    run.issue("get key", "move cover")
    run.travel(run.parent(18))
    run.issue("get torch")
    run.require({18, 13, 195, 90})
    return True


def crossing(run):
    """Cache food by the old man's room before the aqueduct expires."""
    run.issue("get lamp", "light lamp")
    run.travel(run.parent(99))
    run.issue("get bread")
    run.travel(93)
    run.issue("drop bread")
    while True:
        state, commands = run.state.copy(), run.commands
        if lake(run):
            break
        run.state, run.commands = state, commands
        run.travel(172)
        run.travel(93)
        if not run.value(66):
            raise ValueError("aqueduct collapsed")
    run.issue("get bread")
    run.travel(172)
    while run.parent(97) != run.value(0):
        run.travel(93)
        run.travel(172)
    run.issue("wake up old man", "give bread to old man")


def cliff(run):
    """Exchange the chest for assistance, then signal the sailor."""
    run.travel(run.parent(65))
    run.wait(79)
    run.issue("tie chest to rope")
    run.wait(178)
    run.issue("grab rope", "get chest")
    run.require({213, 65})
    run.travel(73)
    run.travel(181)
    run.wait(164)
    run.issue("hello sailor", "get vial")
    run.require({22})


def duel(run):
    """Recover the hood without killing the figure or losing the duel."""
    while True:
        state, commands = run.state.copy(), run.commands
        run.travel(123)
        while run.parent(110) != 123:
            run.issue("wait")
        while run.value(0) == 123 and run.value(16) > 1:
            run.issue("kill figure with sword")
        if run.value(0) == 123:
            run.issue("remove hood")
            if run.parent(148) == 35:
                break
        run.state, run.commands = state, commands
        run.issue("wait")
    run.issue("drop sword", "get cloak")
    run.travel(6)
    run.issue("drop chest")


def museum(run):
    """Move the machine into the vault and smuggle the ring back under its seat."""
    present = run.value(43)
    run.travel(run.parent(122))
    run.wait(5)
    while run.parent(122) != 103:
        run.travel(103, push=True)
        if run.parent(122) != 103:
            run.travel(run.parent(122))
    run.issue("get in machine", "set dial to 776", "press button")
    run.wait(10, 0, "open stone door")
    run.issue("get ring")
    run.require({111})
    run.travel(run.parent(122))
    run.issue("lift seat", "hide ring under seat", "get in golden machine")
    run.issue(
        f"set dial to {present}",
        "press button",
        "get out of golden machine",
        "lift seat",
    )
    run.travel(run.parent(13))
    run.issue("get all")
    run.require(EQUIPMENT - {77})


def dungeon(run):
    """Rotate the mirror, evade the sentinels and enlist the Dungeon Master."""
    run.require(EQUIPMENT | {22})
    run.travel(98)
    run.issue("press button")
    while run.value(0) != 160 and run.value(107):
        run.issue("n")
    run.issue("raise short pole")
    run.wait(191, 180, "press white panel")
    run.issue("lower short pole", "push pine panel", "n")
    run.issue("open vial", "drink liquid")
    while run.value(0) != 224 and run.value(20):
        run.issue("n")
    run.travel(105)
    run.issue("knock on door")
    run.travel(36)
    run.issue("read book", "turn dial to 4", "press button", "dungeon master, wait")
    run.travel(45)
    run.issue("dungeon master, turn dial to 8 and press button")
    run.issue("unlock bronze door with key", "open bronze door")
    if run.value(0) != 204 or run.value(1) != 7:
        raise ValueError("incomplete quest")
    run.commands.append(run.graph[204][46]["move"])


def puzzle(run):
    """Solve the current board and return by the ladder."""
    run.travel(194)
    run.issue(*royal(run.data, run.value(94), run.value(106)))
    run.require({77})


def plan(story, solver, seed):
    """Plan from boot using the release-specific puzzle rules."""
    run = Run(story, solver, seed)
    for task in (
        progress := tqdm([crossing, cliff, duel, museum, puzzle, dungeon], unit="goal")
    ):
        progress.set_description(task.__name__)
        task(run)
    return run.commands

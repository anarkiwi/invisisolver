"""Plan Zork III release 25 using the story map, puzzle board and live VM."""

from collections import deque
from functools import lru_cache, partial
from heapq import heappop, heappush
from struct import unpack_from

import networkx as nx
from tqdm import tqdm

from tools import (
    dispatch,
    model,
    panel,
    room_map,
    plan_study,
    story_goal,
    story_inventory,
    story_routes,
    story_transfer,
    task_plan,
    world,
)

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


class Run:
    """Validate decisions at native prompts and retain the successful branch."""

    def __init__(self, story, solver, seed):
        self.trace = partial(panel.replay_trace, solver, story, seed)
        self.data = story.read_bytes()
        fields = world.inventory(self.data)
        ir, roots = dispatch.expand(solver, story, self.data, fields, ["--handlers"])
        routes = room_map.compile_graph(ir, roots, fields)
        self.graph = story_routes.network(routes)
        self.goal = story_goal.discover(
            story, solver, ir, roots, plan_study.ENDINGS["zork3"][0]
        )
        self.state = {k: v["initial"] for k, v in fields.items()}
        self.commands = []
        self.issue()
        (self.gate,) = story_inventory.gates(ir, fields, routes, self.state)
        (self.gate["transfer"],) = story_transfer.transfers(
            ir, self.gate["equipment"], room=0
        )

    @property
    def player(self):
        """The actor slot inferred from the parser at boot."""
        return self.gate["player"]

    def save(self, _name):
        """Snapshot the observed state at an accepted input boundary."""
        return self.state.copy(), len(self.commands)

    def restore(self, _name, checkpoint):
        """The next replay reconstructs the VM from the accepted prefix."""
        self.state, count = checkpoint
        del self.commands[count:]

    def value(self, slot):
        """Read an observed global."""
        return self.state[f"global:{slot}"]

    def parent(self, obj):
        """Resolve object custody at this prompt."""
        return self.state[f"parent:{obj}"]

    def issue(self, *commands):
        """Advance through a block of actions."""
        prefix = self.commands + list(commands)
        turns = self.trace(prefix)
        for turn in turns[len(self.commands) + bool(self.commands) :]:
            self.state.update((k, v) for k, _, v in model.deltas(turn))
        self.commands[:] = prefix
        if self.value(2) >= 1000:
            raise ValueError(("deadline", commands))

    def travel(self, target, push=False):
        """Bind moves and door operations from the lifted graph."""
        path = story_routes.itinerary(
            self.graph,
            self.value(0),
            target,
            closed=lambda door: not self.state[f"attribute:{door}:11"],
        )
        actions = []
        for move, _, door in path:
            if door:
                actions.append("open " + DOORS[door])
            if push:
                move = "push golden machine " + {"e": "east", "s": "south"}[move]
            actions.append(move)
        if actions:
            self.issue(*actions)
        if self.value(0) != target:
            raise ValueError(("route", target, actions, self.value(0)))

    def wait(self, slot, value=1, action="wait"):
        """Synchronize with a callback's observed state."""
        while self.value(slot) != value:
            self.issue(action)

    def require(self, items):
        """Reject incomplete custody before a one-way transition."""
        missing = {i for i in items if self.parent(i) != self.player}
        if missing:
            raise ValueError(("missing", missing, self.value(0)))


def dive(run, item, noun):
    """Recover a submerged object before the automatic surfacing."""
    run.issue("jump in lake", "d")
    if run.value(0) != 12:
        return False
    while run.value(0) == 12:
        run.issue("get " + noun)
    return run.value(0) == 184 and run.parent(item) == run.player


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

    def reposition(game):
        game.travel(172)
        game.travel(93)
        if not game.value(66):
            raise ValueError("aqueduct collapsed")

    task_plan.retry(run, lake, reposition)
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


def duel(run):
    """Recover the hood without killing the figure or losing the duel."""

    transfer = run.gate["transfer"]
    take, *recover = transfer["commands"]

    def unmask(game):
        game.travel(123)
        while game.parent(transfer["carrier"]) != 123:
            game.issue("wait")
        while (
            game.value(0) == 123
            and game.state[transfer["condition"]] > transfer["value"]
        ):
            game.issue("kill figure with sword")
        if (
            game.value(0) != 123
            or game.state[transfer["condition"]] != transfer["value"]
        ):
            return False
        game.issue(take)
        return game.parent(transfer["item"]) == game.player

    task_plan.retry(run, unmask, lambda game: game.issue("wait"))
    run.issue("drop sword", *recover)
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


def dungeon(run):
    """Rotate the mirror, evade the sentinels and enlist the Dungeon Master."""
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
    run.travel(run.gate["source"])
    run.require(run.gate["equipment"])
    run.issue(run.gate["command"])
    if run.value(0) != run.gate["target"]:
        raise ValueError("equipment gate did not open")
    run.travel(36)
    run.issue("read book", "turn dial to 4", "press button", "dungeon master, wait")
    run.travel(45)
    run.issue("dungeon master, turn dial to 8 and press button")
    run.issue("unlock bronze door with key", "open bronze door")
    source, target = run.value(0), run.goal["room"]
    if not run.graph.has_edge(source, target):
        raise ValueError("unreachable ending")
    run.commands.append(run.graph[source][target]["cmd"])


def puzzle(run):
    """Solve the current board and return by the ladder."""
    run.travel(194)
    run.issue(*royal(run.data, run.value(94), run.value(106)))


def plan(story, solver, seed, report=None):
    """Regress dungeon equipment through the operations that secure it."""
    run = Run(story, solver, seed)
    if report is not None:
        report.update(goal=run.goal, gate=run.gate)
    transfer = run.gate["transfer"]
    equipment = set(run.gate["equipment"])
    providers = {
        crossing: (set(), {13, 18, 90}),
        cliff: ({18}, {22, 65, 213}),
        duel: ({65}, {transfer["item"], *transfer["released"]}),
        museum: (equipment - {77, 111}, {111}),
        puzzle: ({18}, {77}),
    }
    return task_plan.collect(
        run, providers, (dungeon, equipment | {22}), run.player, report
    )

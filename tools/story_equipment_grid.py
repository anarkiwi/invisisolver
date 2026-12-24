"""Recognize room-local push grids with indexed inventory and guarded exits."""

from dataclasses import dataclass
from heapq import heappop, heappush
from struct import unpack_from

import networkx as nx
from tqdm import tqdm

from tools import finite_plan, location_ir, location_plan, victory_slice


def slot(value):
    """Read the persistent slot of a global operand."""
    return value.get("global", {}).get("slot")


def step_map(fn):
    """Find the direction table used to add a signed offset to the current cell."""
    for expr in fn["defs"].values():
        if expr["op"] != "add":
            continue
        for arg in expr["args"]:
            if "result" not in arg:
                continue
            for call in fn["effects"]:
                if (
                    call["pc"] == arg["result"]
                    and call["op"] == "call"
                    and len(call["args"]) == 3
                ):
                    return slot(call["args"][2])
    return None


def offsets(data, compiler, table):
    """Decode counted pairs of object identifiers and signed steps."""
    base = compiler.initial[f"global:{table}"]
    length = unpack_from(">H", data, base)[0]
    if not length or length % 2 or base + 2 * length + 2 > len(data):
        return {}
    return {
        delta: key
        for key, delta in (
            unpack_from(">Hh", data, base + i) for i in range(2, 2 * length + 2, 4)
        )
    }


def exits(compiler, arc):
    """The destination action returns to the entrance under a literal table guard."""
    for root, fn in compiler.index.functions.items():
        if not any(
            label.startswith(f"property:{arc.target}:")
            for label in compiler.index.roots[root]
        ):
            continue
        for pc, result in fn["exits"].items():
            if result.get("return", {}).get("word") != arc.source:
                continue
            guards = [
                victory_slice.predicate(fn, *test) for test in fn["guards"].get(pc, ())
            ]
            tests = {k: vs[0] for k, vs, p in guards if k and p and len(vs) == 1}
            position = {
                k
                for k, v in tests.items()
                if arc.rule["effects"].get(k) == v and k.startswith("global:")
            }
            arrays = [k for k in tests if k.startswith("array:") and "*" not in k]
            direct = [v for k, v in tests.items() if compiler.roles.get(k) == "direct"]
            if (
                len(position) == len(arrays) == len(direct) == 1
                and str(direct[0]) in compiler.directions
            ):
                key = arrays[0]
                _, array, cell, size = key.split(":")
                if size == "2":
                    yield fn, position.pop(), int(array), int(cell), tests[
                        key
                    ], compiler.directions[str(direct[0])][0]


def containers(compiler, room, position):
    """Match a cell-indexed table of children to its record stride."""
    for fn in compiler.index.functions.values():
        if not any(
            e["op"] == "move"
            and e["args"][1].get("word") == room
            and "ref" in e["args"][0]
            for e in fn["effects"]
        ):
            continue
        for effect in fn["effects"]:
            if effect["op"] != "store_word":
                continue
            table, offset, _ = effect["args"]
            mul = fn["defs"].get(str(offset.get("ref")), {})
            if mul.get("op") != "mul":
                continue
            width, base = mul["args"]
            sub = fn["defs"].get(str(base.get("ref")), {})
            if (
                sub.get("op") == "sub"
                and f"global:{slot(sub['args'][0])}" == position
                and width.get("word")
            ):
                yield slot(table), width["word"], sub["args"][1]["word"]


def hidden(compiler, room, position, items):
    """Locate inventory placed into an indexed cell by startup code."""
    for table, width, origin in containers(compiler, room, position):
        for owner, fn in compiler.index.functions.items():
            if "entry" not in compiler.index.roots[owner]:
                continue
            for effect in fn["effects"]:
                if effect["op"] == "store_word":
                    array, offset, value = effect["args"]
                    if (
                        slot(array) == table
                        and value.get("word") in items
                        and "word" in offset
                    ):
                        yield value["word"], offset["word"] // width + origin


def pushes(compiler, position, array):
    """Match an adjacent-to-next-cell copy and the corresponding source clear."""
    for fn in compiler.index.functions.values():
        stores = [
            e["args"]
            for e in fn["effects"]
            if e["op"] == "store_word" and slot(e["args"][0]) == array
        ]
        if len(stores) != 2 or stores[0][2] != {"word": 0}:
            continue
        src = stores[0][1]
        dst = stores[1][1]
        lookup = fn["defs"].get(str(stores[1][2].get("ref")), {})
        if lookup.get("op") != "word_at" or lookup["args"][1] != src:
            continue
        calls = {e["pc"]: e for e in fn["effects"] if e["op"] == "call"}
        if src.get("result") not in calls or dst.get("result") not in calls:
            continue
        start = calls[src["result"]]
        second = calls[dst["result"]]
        if (
            second["args"][:2] != [start["args"][0], src]
            or f"global:{slot(start['args'][1])}" != position
        ):
            continue
        yield fn, start, compiler.index.functions[start["args"][0]["word"] * 2]


def commands(compiler, fn, start):
    """Extract the action template selected on the push branch."""
    for guard in fn["guards"].get(str(start["pc"]), ()):
        key, values, yes = victory_slice.predicate(fn, *guard)
        if yes and compiler.roles.get(key) == "action":
            for action in values:
                for row in compiler.templates[action]:
                    if (
                        row["template"]
                        and row["template"].count("<") == 1
                        and "<direct>" in row["template"]
                    ):
                        yield row["template"]


def limit(fn, position):
    """Recover the upper bound of the cell-plus-direction expression."""
    for expr in fn["defs"].values():
        if expr["op"] == "signed_gt":
            ref, bound = expr["args"]
            add = fn["defs"].get(str(ref.get("ref")), {})
            if add.get("op") == "add" and any(
                f"global:{slot(v)}" == position for v in add["args"]
            ):
                return bound.get("word")
    return None


@dataclass
class Grid:
    """A board of static barriers and pushable cells with one distinguished tile."""

    cells: tuple
    width: int
    entry: int
    goal: int
    tile: int
    pickup: int

    def adjacent(self, cell, delta):
        """Constrain move endpoints to the same row or column."""
        other = cell + delta
        if 0 < other < len(self.cells) and (
            abs(delta) != 1 or (other - 1) // self.width == (cell - 1) // self.width
        ):
            return other
        return None

    def graph(self):
        """Build a grid independent of transient occupancy."""
        return nx.Graph(
            (cell, dst)
            for cell in range(1, len(self.cells))
            for step in (1, self.width)
            if (dst := self.adjacent(cell, step))
        )

    def region(self, start, occupied):
        """Canonicalize all legal walks with a bit-parallel flood fill."""
        free = ((1 << len(self.cells)) - 2) & ~occupied
        left = sum(1 << i for i in range(1, len(self.cells), self.width))
        right = left << (self.width - 1)
        region = 1 << start
        while True:
            spread = free & (
                region
                | (region << self.width)
                | (region >> self.width)
                | ((region & ~left) >> 1)
                | ((region & ~right) << 1)
            )
            if spread == region:
                return region
            region = spread

    def options(self, rock):
        """Every push needs an open stance on the opposite side."""
        triples = {}
        for src in range(1, len(self.cells)):
            triples[src] = []
            for step in (1, -1, self.width, -self.width):
                stance = self.adjacent(src, -step)
                dst = self.adjacent(src, step)
                if (
                    stance
                    and dst
                    and not rock & ((1 << stance) | (1 << dst) | (1 << src))
                ):
                    triples[src].append((stance, dst))
        return triples

    def lanes(self, options):
        """Reverse pushes from the tested exit tile ignoring competing movable cells."""
        costs = {}
        queue = [(0, 0, self.goal, 1 << self.goal)]
        while queue:
            trapped, depth, dst, lane = heappop(queue)
            if dst in costs:
                continue
            costs[dst] = depth, lane
            for src, moves in options.items():
                if src not in costs and any(end == dst for _, end in moves):
                    border = any(
                        self.adjacent(src, d) is None
                        for d in (1, -1, self.width, -self.width)
                    )
                    heappush(
                        queue, (trapped + border, depth + 1, src, lane | (1 << src))
                    )
        return costs

    def successors(self, state, rock, options, costs):
        """Keep only pushes preserving a relaxed path to the distinguished goal."""
        walls, tile, region = state[:3]
        todo = walls
        while todo:
            bit = todo & -todo
            src = bit.bit_length() - 1
            todo ^= bit
            for stance, dst in options[src]:
                after = dst if src == tile else tile
                if (
                    after not in costs
                    or dst == self.entry
                    and not options[dst]
                    or walls & (1 << dst)
                    or not region & (1 << stance)
                ):
                    continue
                moved = (walls ^ bit) | (1 << dst)
                yield (
                    moved,
                    after,
                    self.region(src, moved | rock),
                    state[3] or src == self.pickup,
                ), (stance, src)

    def plan(self, bound):
        """Prioritize lanes with fewer remaining blocking cells."""
        rock = sum(1 << i for i, v in enumerate(self.cells) if v == 1)
        walls = sum(1 << i for i, v in enumerate(self.cells) if v > 1)
        options = self.options(rock)
        costs = self.lanes(options)
        initial = (
            walls,
            self.cells.index(self.tile),
            self.region(self.entry, walls | rock),
            False,
        )
        prior = {initial: None}
        queue = [(0, 0, 0, initial)]
        with tqdm(desc="push configurations", unit="board") as progress:
            while queue and progress.n < bound:
                _, _, depth, state = heappop(queue)
                progress.update()
                if state[3] and state[1] == self.goal and state[2] & (1 << self.entry):
                    return path(prior, state)
                for nxt, move in self.successors(state, rock, options, costs):
                    if nxt not in prior:
                        prior[nxt] = state, move
                        priority = costs[nxt[1]]
                        heappush(
                            queue,
                            (
                                (nxt[0] & priority[1]).bit_count(),
                                priority[0],
                                depth + 1,
                                nxt,
                            ),
                        )
        return None

    def expand(self, moves, walk, push, take):
        """Expand push stances into walks and pick up the exposed object."""
        cells = list(self.cells)
        graph = self.graph()
        current = self.entry
        acquired = False
        for stance, src in [*moves, (self.entry, None)]:
            route = nx.shortest_path(
                graph.subgraph(i for i, v in enumerate(cells) if not v), current, stance
            )
            for left, right in nx.utils.pairwise(route):
                yield walk[right - left]
            if src:
                step = src - stance
                yield push[step]
                cells[src + step], cells[src] = cells[src], 0
                current = src
                if src == self.pickup and not acquired:
                    yield from take
                    acquired = True


def path(prior, last):
    """Read the push backpointers."""
    result = []
    while prior[last]:
        last, move = prior[last]
        result.append(move)
    return result[::-1]


def controls(compiler, data, fn, position, array):
    """Pair each board offset with a walking direction and a push command."""
    if step_map(fn) is None:
        return
    directions = offsets(data, compiler, step_map(fn))
    for handler, start, adjacent in pushes(compiler, position, array):
        fixed = step_map(adjacent)
        if fixed is None:
            continue
        objects = offsets(data, compiler, fixed)
        width = max(map(abs, objects), default=0)
        if (
            width <= 1
            or objects.keys() != {width, -width, 1, -1}
            or not objects.keys() <= directions.keys()
        ):
            continue
        template = min(commands(compiler, handler, start), key=len, default=None)
        if not template:
            continue
        walk = {d: compiler.directions[str(directions[d])][0] for d in objects}
        push = {
            d: template.replace(
                "<direct>",
                " ".join((compiler.lexicon[2][i][0], compiler.lexicon[1][i][0])),
            )
            for d, i in objects.items()
        }
        yield width, walk, push


def layout(data, compiler, fn, position, array):
    """Read the bounded board referenced by a movement helper."""
    size = limit(fn, position)
    memory = compiler.initial[f"global:{array}"]
    if size and 0 < memory < memory + 2 * (size + 1) <= len(data):
        return unpack_from(f">{size+1}H", data, memory)
    return ()


def puzzles(compiler, data, arc, items):
    """Bind matching entry, item records, grid controls and the enabling exit."""
    for fn, position, array, goal, tile, leave in exits(compiler, arc):
        cells = layout(data, compiler, fn, position, array)
        if cells.count(tile) != 1:
            continue
        for item, cell in hidden(compiler, arc.target, position, items):
            for controls_here in controls(compiler, data, fn, position, array):
                yield Grid(
                    cells,
                    controls_here[0],
                    arc.rule["effects"][position],
                    goal,
                    tile,
                    cell,
                ), item, leave, controls_here[1:]


def boards(args, compiler, arcs, items):
    """Turn an indexed sub-room into a verified-on-replay equipment operation."""
    data = args.story.read_bytes()
    take = finite_plan.Relation({"actions": sorted(compiler.take)})
    for arc in arcs:
        if arc.source == arc.target or not any(
            k.startswith("global:") and k != location_ir.HERE
            for k in arc.rule.get("effects", {})
        ):
            continue
        for grid, item, leave, actions in puzzles(compiler, data, arc, items):
            command = compiler.render(take, arc.target, [item], [])
            if command and (moves := grid.plan(args.limit)):
                inputs = (
                    *arc.commands,
                    *grid.expand(moves, *actions, command),
                    leave,
                )
                rule = {
                    "guards": arc.rule["guards"],
                    "effects": {f"parent:{item}": compiler.player},
                }
                yield location_plan.Arc(
                    arc.source, arc.source, rule, inputs, len(inputs)
                )

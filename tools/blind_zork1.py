"""Plan treasure expeditions against the live Zork I interpreter."""

import logging
import re
import subprocess
from collections import defaultdict
from contextlib import contextmanager

import networkx as nx
from tqdm import tqdm

from tools import room_map, task_plan, world

NOUNS = {
    10: "jade",
    12: "torch",
    17: "matchbook",
    23: "trident",
    26: "candles",
    58: "rope",
    60: "coal",
    80: "canary",
    83: "bell",
    92: "painting",
    97: "coins",
    105: "egg",
    109: "pump",
    114: "screwdriver",
    119: "emerald",
    126: "scarab",
    132: "shovel",
    133: "bauble",
    140: "skull",
    146: "lamp",
    154: "gold",
    165: "nasty knife",
    179: "coffin",
    192: "diamond",
    196: "book",
    201: "bar",
    204: "sceptre",
    214: "bracelet",
    217: "garlic",
    227: "sword",
    229: "trunk",
    236: "wrench",
    242: "chalice",
}
CASE = 197
PLAYER = 44


class Blocked(ValueError):
    """An attempted expedition failed a live check."""


def routes(graph):
    """Keep deterministic walks and the Loud Room entry before its special prompt."""
    exits = defaultdict(set)
    for edge in graph["edges"]:
        if "directions" in edge:
            exits[edge["object"], edge["directions"][0]].add(edge["to"])
    net = nx.DiGraph()
    for (src, cmd), targets in exits.items():
        if len(targets) == 1:
            net.add_edge(src, next(iter(targets)), cmd=cmd)
        elif 205 in targets:
            net.add_edge(src, 205, cmd=cmd)
    chimney = [(220, 27), (27, 220)]
    grating = [(160, 216), (216, 160)]
    cyclops = [(75, 117), (78, 117)]
    net.remove_edges_from(chimney + grating + cyclops + [(33, 75), (129, 176)])
    return net


class Game:
    """Read prompts, fork checkpoints and retain only successful player inputs."""

    def __init__(self, vm, graph):
        self.vm = vm
        self.commands = []
        self.net = routes(graph)
        self.room = None
        self.query("continue")

    def query(self, op):
        """Synchronize on the room global after each debugger request."""
        print(op, "global 0", sep="\n", file=self.vm.stdin, flush=True)
        lines = []
        for line in self.vm.stdout:
            if line.startswith("value="):
                self.room = int(line[6:])
                return "".join(lines)
            if not line.startswith(("Input ", "Ready ", ">Input ")):
                lines.append(line)
        raise RuntimeError(op)

    def lit(self):
        """Read the lamp ON attribute before spending another turn on combat."""
        row = re.search(r"\[([0-9a-f, ]+)\]", self.query("object 146"))[1]
        return bool(int(row.split(",")[2], 16) & 0x10)

    def parent(self, item):
        """Read an object location at the current prompt."""
        return int(re.search(r"\[([0-9a-f]+)\]", self.query(f"parent {item}"))[1], 16)

    def issue(self, cmd):
        """Keep player commands separate from debugger operations."""
        self.commands.append(cmd)
        text = self.query("input " + cmd)
        logging.debug("%s %s %s", self.room, cmd, text.strip())
        if "You have died" in text:
            raise Blocked(cmd, text)
        return text

    def walk(self, dest):
        """Validate each shortest-path step and handle room prompts."""
        while self.room != dest:
            try:
                nxt = nx.shortest_path(self.net, self.room, dest)[1]
            except nx.NetworkXNoPath as err:
                raise Blocked(self.room, dest) from err
            src = self.room
            cmd = self.net[src][nxt]["cmd"]
            if src == 75 and nxt == 33 and self.parent(150) == 0:
                self.issue("open trap door")
            text = self.issue(cmd)
            if self.room == 205 and "deafeningly" in text:
                self.issue("echo")
            if self.room != nxt:
                raise Blocked(src, cmd, nxt, text)

    def move(self, item, parent, cmd):
        """Require a transfer to establish its expected containment."""
        if self.parent(item) != parent:
            text = self.issue(cmd)
            if self.parent(item) != parent:
                raise Blocked(item, parent, text)

    def get(self, *items):
        """Acquire missing inventory."""
        for item in items:
            self.move(item, PLAYER, "get " + NOUNS[item])

    def drop(self, *items):
        """Stage objects at the current location."""
        for item in items:
            self.move(item, self.room, "drop " + NOUNS[item])

    def put(self, item, box, name):
        """Verify storage in a particular container."""
        self.move(item, box, f"put {NOUNS[item]} in {name}")

    def deposit(self, *items):
        """Return trophies to the case for deposit credit."""
        self.walk(75)
        for item in items:
            self.put(item, CASE, "case")

    def save(self, name):
        """Pair an interpreter checkpoint with its command prefix."""
        self.query("checkpoint " + name)
        return len(self.commands)

    def restore(self, name, count):
        """Roll back the VM and the provisional history together."""
        self.query("restore " + name)
        del self.commands[count:]


@contextmanager
def session(story, solver, seed):
    """Start the native debugger with dfrotz-compatible random numbers."""
    graph = room_map.extract(story, solver)
    with subprocess.Popen(
        [solver, story, "--debug", "--frotz", f"--seed={seed}"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as vm:
        try:
            yield Game(vm, graph)
        finally:
            vm.stdin.close()


def house(g):
    """Gather equipment and stage loads before descending."""
    g.walk(5)
    g.get(105)
    g.walk(85)
    g.issue("open window")
    g.walk(27)
    g.issue("open sack")
    g.get(217)
    g.walk(75)
    g.get(146, 227)
    g.issue("move rug")
    g.issue("open trap door")
    g.issue("light lamp")
    g.walk(187)
    g.get(58, 165)
    g.walk(75)
    g.drop(217, 165, 58)


def troll(g):
    """Find a safe descent with the sword."""
    retry(g, descent)


def descent(g):
    """Retire the sword after clearing the passage."""
    g.walk(127)
    fight(g, 150, 227, "troll")
    g.drop(227)


def fight(g, opponent, weapon, noun):
    """Require a decisive encounter while retaining the weapon."""
    while g.parent(opponent) == g.room:
        if g.parent(weapon) != PLAYER:
            raise Blocked("disarmed")
        g.issue(f"kill {noun} with {NOUNS[weapon]}")
    if g.parent(opponent):
        raise Blocked("opponent escaped")


def maze(g):
    """Open the shortcut from the far side of the maze."""
    g.walk(218)
    g.get(97)
    g.walk(78)
    g.issue("ulysses")
    g.net.add_edge(78, 117, cmd="e")
    g.net.add_edge(75, 117, cmd="w")
    g.walk(75)
    g.issue("open case")
    g.deposit(97)


def hades(g):
    """Use the bell, candles and book to reach the skull."""
    g.get(58)
    g.walk(120)
    g.get(17)
    g.walk(11)
    g.issue("tie rope to railing")
    g.walk(18)
    g.get(12)
    g.walk(2)
    g.get(83)
    g.walk(129)
    g.get(196, 26)
    g.net.add_edge(129, 176, cmd="d")
    g.walk(38)
    g.issue("ring bell")
    g.get(26)
    g.issue("light match")
    g.issue("light candles with match")
    g.issue("read book")
    g.walk(13)
    g.get(140)
    g.walk(52)
    g.issue("rub mirror")
    g.walk(31)
    g.drop(196, 17, 26)
    g.deposit(140, 12)
    if g.parent(105) == PLAYER:
        g.drop(105)


def coffin(g):
    """Use the altar to extract the heavy coffin."""
    g.walk(241)
    g.get(179)
    g.walk(129)
    g.issue("pray")
    g.walk(75)
    g.issue("open coffin")
    g.get(204)
    g.deposit(179)


def rainbow(g):
    """Cross on the sceptre bridge and excavate the scarab."""
    g.issue("turn off lamp")
    g.walk(125)
    g.issue("wave sceptre")
    g.get(154)
    g.issue("light lamp")
    g.walk(30)
    g.get(132)
    g.walk(155)
    while "scarab" not in g.issue("dig sand with shovel"):
        if g.parent(132) != PLAYER:
            raise Blocked("lost shovel")
    g.drop(132)
    g.get(126)
    g.walk(47)
    g.issue("turn off lamp")
    g.deposit(154, 204, 126)
    g.issue("light lamp")


def gallery(g):
    """Use the chimney while carrying only the lamp and painting."""
    g.walk(122)
    g.get(92)
    g.walk(220)
    g.issue("u")
    g.deposit(92)


def thief(g):
    """Resolve the egg and the chalice in a single encounter."""
    retry(g, treasury)


def retry(g, operation):
    """Shift the encounter from a safe prompt while light remains."""
    while g.lit():
        start = g.save(operation.__name__)
        try:
            operation(g)
            return
        except Blocked as exc:
            logging.debug("rejected %s", exc)
            g.restore(operation.__name__, start)
            g.issue("hello")
    raise Blocked(operation.__name__)


def treasury(g):
    """Offer the egg only if the thief has not already taken it."""
    if g.parent(105) == 75:
        g.get(105)
    g.get(165)
    g.walk(82)
    if g.parent(105) == PLAYER:
        g.issue("give egg to thief")
    g.walk(78)
    g.issue("wait")
    g.walk(82)
    fight(g, 164, 165, "thief")
    g.issue("look")
    g.drop(165)
    g.get(105, 80, 242)
    g.deposit(105, 242)


def bird(g):
    """Use the intact canary in the forest."""
    g.issue("turn off lamp")
    g.walk(238)
    g.issue("wind canary")
    g.get(133)
    g.deposit(80, 133)
    g.get(217)
    g.issue("light lamp")


def dam(g):
    """Drain the reservoir and stage mine tools on the crossing."""
    g.walk(205)
    g.get(201)
    g.walk(224)
    g.get(236, 114)
    g.issue("push yellow button")
    g.walk(178)
    g.issue("turn bolt with wrench")
    g.drop(236)
    g.walk(123)
    while "dropping" in g.issue("look"):
        g.issue("wait")
    g.walk(95)
    g.drop(114, 217)
    g.walk(4)
    g.get(23)
    g.walk(95)
    g.deposit(201, 23)


def river(g):
    """Use the current to reach the buoy and return by the bridge."""
    g.get(12)
    g.issue("turn off lamp")
    g.walk(191)
    g.get(109)
    g.walk(111)
    g.issue("inflate boat with pump")
    g.drop(109)
    g.issue("board boat")
    g.issue("launch")
    while g.room in (37, 174, 45):
        g.issue("wait")
    g.issue("get buoy")
    g.walk(30)
    g.issue("get out")
    g.issue("open buoy")
    g.get(119)
    g.deposit(119)


def mine(g):
    """Use the basket to bypass the gas room and narrow passage."""
    g.issue("drop buoy")
    g.walk(95)
    g.get(114, 217)
    g.walk(245)
    g.issue("light lamp")
    g.put(12, 108, "basket")
    g.put(114, 108, "basket")
    g.walk(156)
    g.get(60)
    g.walk(245)
    g.put(60, 108, "basket")
    g.issue("lower basket")
    g.walk(8)
    g.issue("drop all")
    g.walk(249)
    g.get(12, 114, 60)
    g.walk(89)
    g.issue("open machine")
    g.put(60, 207, "machine")
    g.issue("close machine")
    g.issue("turn switch with screwdriver")
    g.issue("open machine")
    g.get(192)
    g.walk(249)
    g.put(192, 108, "basket")
    g.put(12, 108, "basket")
    g.drop(114)
    g.walk(8)
    g.get(146, 217)
    g.walk(46)
    g.get(214)
    g.walk(245)
    g.issue("raise basket")
    g.get(12, 192)
    g.issue("turn off lamp")
    g.walk(235)
    g.get(10)
    g.deposit(192, 214, 10)


def trunk(g):
    """Reserve the last torch journey for the heaviest remaining trophy."""
    g.drop(217, 146)
    g.walk(95)
    g.get(229)
    g.deposit(229, 12)


def barrow(g):
    """Enter the unlocked ending room."""
    g.walk(244)
    g.issue("enter barrow")


def expeditions(story):
    """Regress the intact trophy set through expedition prerequisites."""
    fields = world.inventory(story.read_bytes())
    trophies = {
        int(k.split(":")[1])
        for k, v in fields.items()
        if k.startswith("property:") and k.endswith(":12") and v["initial"]
    } - {115, 149}
    providers = {
        house: (set(), {"sword", "tools"}),
        troll: ({"sword"}, {"passage"}),
        maze: ({"passage"}, {97, "shortcut"}),
        hades: ({"tools", "shortcut"}, {140, "torch", "rope tied"}),
        coffin: ({"rope tied"}, {179, "sceptre"}),
        rainbow: ({"sceptre"}, {154, 204, 126, "bridge"}),
        gallery: ({"passage"}, {92}),
        thief: ({97, 140, 179, 154, 92}, {105, 242, "canary"}),
        bird: ({"canary"}, {80, 133, "garlic"}),
        dam: ({"garlic"}, {201, 23, "drained"}),
        river: ({"drained", "bridge", "torch"}, {119, "portable light"}),
        mine: ({"portable light", "garlic"}, {192, 214, 10}),
        trunk: ({192, "drained"}, {229, 12}),
    }
    ops = [
        (fn.__name__, fn, {str(k) for k in needs}, {str(k) for k in outputs})
        for fn, (needs, outputs) in providers.items()
    ]
    ops.append(("barrow", barrow, set(map(str, trophies)), set()))
    return task_plan.schedule(ops, "barrow"), trophies


def plan(story, solver, seed):
    """Execute a trophy plan with live containment and encounter checks."""
    graph, trophies = expeditions(story)
    with session(story, solver, seed) as game, tqdm(
        total=len(graph), unit="goal"
    ) as progress:
        for name in nx.lexicographical_topological_sort(graph, key=list(graph).index):
            progress.set_description(name)
            if name == "barrow":
                missing = {i for i in trophies if game.parent(i) != CASE}
                if missing:
                    raise Blocked("undeposited treasures", missing)
            graph.nodes[name]["operation"](game)
            progress.update()
        return game.commands

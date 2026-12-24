"""Schedule Suspended release 8 repairs and solve the live reset handler."""

from dataclasses import dataclass
from functools import partial
import json
from pathlib import Path
import subprocess

import networkx as nx
from tqdm import tqdm

from tools import exchange, model, panel, suspended

WHIZ, POET, AUDA, SENSA, WALDO, IRIS = 144, 146, 149, 152, 155, 158


@dataclass(frozen=True)
class Work:
    """One repair capability with a site and observable postconditions."""

    actor: int
    room: int
    command: str
    effects: tuple = ()


def parent(obj, dest):
    """Containment predicate."""
    return f"parent:{obj}", dest


def hardware(graph, home, machine):
    """Restore Iris's optics and power the reset machine with working chips."""
    store = home(63)
    graph.add_node(
        "tools",
        job=Work(
            WALDO,
            store,
            "take container and grasper",
            (parent(63, WALDO), parent(76, WALDO)),
        ),
    )
    graph.add_node(
        "precise", job=Work(WALDO, store, "install grasper", (("attribute:63:15", 1),))
    )
    graph.add_edge("tools", "precise")
    graph.add_node("station", job=Work(IRIS, machine, ""))
    graph.add_edge("station", "open")
    graph.add_node(
        "open", job=Work(WALDO, machine, "open panel", (("attribute:80:8", 1),))
    )
    graph.add_node(
        "optics",
        job=Work(
            WALDO, machine, "replace rough device with rough object", (parent(71, 80),)
        ),
    )
    graph.add_node(
        "sighted", job=Work(WALDO, machine, "close panel", (("attribute:80:8", 0),))
    )
    nx.add_path(graph, ["precise", "open", "optics", "sighted"])
    graph.add_node(
        "empty",
        job=Work(
            WALDO,
            machine,
            "take burned and fried chip",
            (parent(73, WALDO), parent(75, WALDO)),
        ),
    )
    graph.add_edge("precise", "empty")
    for color, chip, socket in (("yellow", 69, 72), ("red", 70, 74)):
        graph.add_node(
            color,
            job=Work(
                WALDO,
                home(socket),
                f"put {color} ic in {color} socket",
                (parent(chip, socket),),
            ),
        )
        nx.add_path(graph, ["empty", color, "power"])
    graph.add_edge("sighted", "power")
    graph.add_node(
        "power", job=Work(IRIS, machine, "push button", (("attribute:13:8", 1),))
    )
    graph.add_node("isolated", job=Work(IRIS, machine, "get fuse", (parent(10, IRIS),)))
    graph.add_node(
        "seated", job=Work(IRIS, machine, "put fuse in machine", (parent(10, 13),))
    )
    nx.add_path(graph, ["power", "isolated", "seated"])


def instruments(graph, home):
    """Stabilize weather and retrieve the reset transmitter."""
    graph.add_node(
        "climate",
        job=Work(POET, home(55), "turn second dial to 100", (("global:218", 100),)),
    )
    graph.add_node("ride", job=Work(POET, home(58), "get in car", (parent(POET, 58),)))
    graph.add_node("exit", job=Work(POET, 58, "get out of car", (parent(POET, 86),)))
    graph.add_node(
        "camera", job=Work(POET, home(52), "get transm", (parent(52, POET),))
    )
    nx.add_path(graph, ["climate", "ride", "exit", "camera"])


def salvage(graph, home):
    """Share the ramp across a level change and the elevated cutter pickup."""
    shelf = home(home(66))
    graph.add_node("ramp", job=Work(SENSA, home(64), "get wedge", (parent(64, SENSA),)))
    graph.add_node(
        "bridge", job=Work(SENSA, 123, "put ramp at dropoff", (parent(64, 123),))
    )
    graph.add_node("cross", job=Work(SENSA, 124, "get wedge", (parent(64, SENSA),)))
    graph.add_node("base", job=Work(SENSA, shelf, "drop wedge", (parent(64, shelf),)))
    graph.add_node("climb", job=Work(SENSA, shelf, "get on ramp"))
    graph.add_node("cutter", job=Work(SENSA, shelf, "get cu1", (parent(66, SENSA),)))
    graph.add_node("recover", job=Work(SENSA, shelf, "get wedge", (parent(64, SENSA),)))
    graph.add_node(
        "return", job=Work(SENSA, 124, "put ramp at dropoff", (parent(64, 124),))
    )
    nx.add_path(
        graph,
        ["ramp", "bridge", "cross", "base", "climb", "cutter", "recover", "return"],
    )
    room = home(61)
    graph.add_node("assist", job=Work(AUDA, room, ""))
    graph.add_edge("return", "assist")
    graph.add_node(
        "switch", job=Work(SENSA, room, "examine object", (("attribute:61:13", 0),))
    )
    graph.add_node(
        "release", job=Work(SENSA, room, "turn flowswitch", (("attribute:62:8", 1),))
    )
    graph.add_node("expose", job=Work(SENSA, room, "move fred", (parent(60, room),)))
    graph.add_node(
        "cut", job=Work(SENSA, room, "cut cable with cutter", (("attribute:59:9", 1),))
    )
    nx.add_path(graph, ["return", "switch", "release", "expose", "cut"])
    graph.add_edge("assist", "expose")


def repairs(story, solver, guards, state):
    """Recover replacement parts from reset predicates and live socket globals."""

    def home(obj):
        return state[f"parent:{obj}"]

    graph = nx.DiGraph()
    machine = guards["parent:10"]
    hardware(graph, home, home(machine))
    instruments(graph, home)
    salvage(graph, home)
    ir = json.loads(
        subprocess.check_output(
            [solver, story, "--ir", "--handlers"], stderr=subprocess.PIPE
        )
    )
    data = story.read_bytes()
    fields = suspended.inventory(data)
    render = partial(exchange.command, data, fields, ir)
    cables(graph, home, guards, state, render)
    return graph


def cables(graph, home, guards, state, render):
    """Require an isolated machine before removing its spare wire."""
    machine = guards["parent:10"]
    for slot in exchange.SLOTS:
        key = f"global:{slot}"
        wire, old = guards[key], state[key]
        socket = home(old)
        cmd = render(old, wire)
        pickup = home(wire)
        if pickup == machine:
            pickup = home(machine)
            actor, source = WHIZ, "isolated"
            graph.add_edge(wire, "seated")
        else:
            actor, source = SENSA, "cut"
        graph.add_node(
            wire, job=Work(actor, pickup, "get wire", (parent(wire, actor),))
        )
        graph.add_node(
            slot,
            job=Work(actor, home(socket), cmd, (parent(wire, socket), (key, wire))),
        )
        nx.add_path(graph, [source, wire, slot])


def dispatch(graph, priorities, state, names, travelling):
    """Favor the weather deadline and then the longest remaining chain."""
    ready = (k for k, n in graph.in_degree() if not n)
    for node in sorted(ready, key=lambda k: (k != "climate", -priorities[k])):
        job = graph.nodes[node]["job"]
        actor = job.actor
        name = names[str(actor)].lower()
        if state[f"parent:{actor}"] != job.room:
            if actor in travelling:
                continue
            travelling[actor] = job.room
            return None, f"{name},go to {names[str(job.room)].lower()}"
        travelling.pop(actor, None)
        if node == "expose":
            name = f"both {name} and {names[str(AUDA)].lower()}"
        return node, f"{name},{job.command}" if job.command else None
    return None, "wait"


def schedule(graph, names, trace, state):
    """Dispatch independent jobs while other robots are still travelling."""
    priorities = {}
    for node in reversed(list(nx.topological_sort(graph))):
        priorities[node] = 1 + max((priorities[n] for n in graph[node]), default=0)
    commands = []
    travelling = {}
    with tqdm(total=len(graph), unit="repair") as progress:
        while graph:
            finish, cmd = dispatch(graph, priorities, state, names, travelling)
            if cmd:
                commands.append(cmd)
                turns = trace(commands)
                delta = {k: v for k, _, v in model.deltas(turns[-1])}
                state.update(delta)
                if cmd == "wait" and not any(
                    f"parent:{a}" in delta for a in travelling
                ):
                    raise ValueError(("blocked robot travel", travelling))
            if finish is not None:
                missed = {
                    k: (state[k], v)
                    for k, v in graph.nodes[finish]["job"].effects
                    if state[k] != v
                }
                if missed:
                    raise ValueError((finish, missed))
                graph.remove_node(finish)
                progress.update()
    return commands, turns


def plan(story: Path, solver: Path, seed: int) -> list[str]:
    """Solve from the release 8 story and initial VM prompt alone."""
    names, compiler = suspended.lift(solver, story)
    guards = suspended.requirements(compiler)
    trace = partial(panel.replay_trace, solver, story, seed)
    state = {k: v["initial"] for k, v in compiler.memory.fields.items()}
    state.update({k: v for k, _, v in model.deltas(trace([])[0])})
    graph = repairs(story, solver, guards, state)
    commands, turns = schedule(graph, names, trace, state)
    buttons = suspended.reset(compiler, story.read_bytes(), turns, guards["global:129"])
    return commands + [
        f"{names[str(IRIS)].lower()},press {names[str(b)].lower()} circle"
        for b in buttons
    ]

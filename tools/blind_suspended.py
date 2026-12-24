"""Ground Suspended release 8 repairs and solve the live reset handler."""

from dataclasses import dataclass
from functools import partial
import json
from pathlib import Path
import subprocess

from tools import exchange, model, panel, suspended, task_plan, story_goal, plan_study

WHIZ, POET, AUDA, SENSA, WALDO, IRIS = 144, 146, 149, 152, 155, 158


@dataclass(frozen=True)
class Work:
    """One robot capability with a site and observable postconditions."""

    actor: int
    room: int
    command: str
    effects: tuple


def parent(obj, dest):
    """Containment predicate."""
    return f"parent:{obj}", dest


def job(resource, needs, actor, room, command, *effects):
    """Distinguish milestones that restore the same physical state at different sites."""
    return resource, Work(actor, room, command, effects), needs, {resource}


def hardware(home, device, spares, fuse):
    """Restore Iris's optics and power the reset machine with working chips."""
    machine = home(device)
    store = home(63)
    yield job(
        "tools",
        set(),
        WALDO,
        store,
        "take container and grasper",
        parent(63, WALDO),
        parent(76, WALDO),
    )
    yield job(
        "precision", {"tools"}, WALDO, store, "install grasper", ("attribute:63:15", 1)
    )
    yield job("iris at machine", set(), IRIS, machine, "")
    yield job(
        "panel open",
        {"iris at machine", "precision"},
        WALDO,
        machine,
        "open panel",
        ("attribute:80:8", 1),
    )
    yield job(
        "optics",
        {"panel open"},
        WALDO,
        machine,
        "replace rough device with rough object",
        parent(71, 80),
    )
    yield job(
        "vision", {"optics"}, WALDO, machine, "close panel", ("attribute:80:8", 0)
    )
    yield job(
        "sockets empty",
        {"precision"},
        WALDO,
        machine,
        "take burned and fried chip",
        parent(73, WALDO),
        parent(75, WALDO),
    )
    for color, chip, socket in (("yellow", 69, 72), ("red", 70, 74)):
        yield job(
            color + " chip",
            {"sockets empty"},
            WALDO,
            home(socket),
            f"put {color} ic in {color} socket",
            parent(chip, socket),
        )
    yield job(
        "power",
        {"yellow chip", "red chip", "vision"},
        IRIS,
        machine,
        "push button",
        ("attribute:13:8", 1),
    )
    yield job("isolated", {"power"}, IRIS, machine, "get fuse", parent(fuse, IRIS))
    yield job(
        "fuse seated",
        {"isolated"} | spares,
        IRIS,
        machine,
        "put fuse in machine",
        parent(fuse, device),
    )


def instruments(home):
    """Stabilize weather and retrieve the reset transmitter."""
    yield job(
        "climate", set(), POET, home(55), "turn second dial to 100", ("global:218", 100)
    )
    yield job("in car", {"climate"}, POET, home(58), "get in car", parent(POET, 58))
    yield job("car exit", {"in car"}, POET, 58, "get out of car", parent(POET, 86))
    yield job(
        "transmitter", {"car exit"}, POET, home(52), "get transm", parent(52, POET)
    )


def salvage(home):
    """Share the ramp across a level change and the elevated cutter pickup."""
    shelf = home(home(66))
    yield job("ramp", set(), SENSA, home(64), "get wedge", parent(64, SENSA))
    yield job("bridge", {"ramp"}, SENSA, 123, "put ramp at dropoff", parent(64, 123))
    yield job("ramp across", {"bridge"}, SENSA, 124, "get wedge", parent(64, SENSA))
    yield job(
        "platform", {"ramp across"}, SENSA, shelf, "drop wedge", parent(64, shelf)
    )
    yield job("shelf access", {"platform"}, SENSA, shelf, "get on ramp")
    yield job("cutter", {"shelf access"}, SENSA, shelf, "get cu1", parent(66, SENSA))
    yield job(
        "ramp recovered", {"cutter"}, SENSA, shelf, "get wedge", parent(64, SENSA)
    )
    yield job(
        "return bridge",
        {"ramp recovered"},
        SENSA,
        124,
        "put ramp at dropoff",
        parent(64, 124),
    )
    room = home(61)
    yield job("assistance", {"return bridge"}, AUDA, room, "")
    yield job(
        "switch visible",
        {"return bridge"},
        SENSA,
        room,
        "examine object",
        ("attribute:61:13", 0),
    )
    yield job(
        "released",
        {"switch visible"},
        SENSA,
        room,
        "turn flowswitch",
        ("attribute:62:8", 1),
    )
    yield job(
        "exposed",
        {"released", "assistance"},
        SENSA,
        room,
        "move fred",
        parent(60, room),
    )
    yield job(
        "cut cable",
        {"cutter", "exposed"},
        SENSA,
        room,
        "cut cable with cutter",
        ("attribute:59:9", 1),
    )


def repairs(story, solver, guards, state):
    """Bind replacement wires to live sockets and derive the reset requirements."""

    def home(obj):
        return state[f"parent:{obj}"]

    ((key, machine),) = ((k, v) for k, v in guards.items() if k.startswith("parent:"))
    fuse = int(key.split(":")[1])
    wires = {k: v for k, v in sorted(guards.items()) if k.startswith("global:")}
    yield from hardware(
        home,
        machine,
        {f"wire:{wire}" for wire in wires.values() if home(wire) == machine},
        fuse,
    )
    yield from instruments(home)
    yield from salvage(home)
    ir = json.loads(
        subprocess.check_output(
            [solver, story, "--ir", "--handlers"], stderr=subprocess.PIPE
        )
    )
    data = story.read_bytes()
    fields = suspended.inventory(data)
    render = partial(exchange.command, data, fields, ir)
    yield from cables(home, wires, state, render, machine)


def cables(home, wires, state, render, machine):
    """Bind the spare wire to isolation and the salvaged wire to the cutter."""
    required = {"fuse seated", "transmitter"}
    for key, wire in wires.items():
        old = state[key]
        held = f"wire:{wire}"
        if home(wire) == machine:
            actor, source, pickup = WHIZ, "isolated", home(machine)
        else:
            actor, source, pickup = SENSA, "cut cable", home(wire)
        yield job(held, {source}, actor, pickup, "get wire", parent(wire, actor))
        yield job(
            key,
            {held},
            actor,
            home(home(old)),
            render(old, wire),
            parent(wire, home(old)),
            (key, wire),
        )
        required.add(key)
    yield job("reset", required, IRIS, home(machine), "")


class Crew:
    """Advance one robot command at a time and validate its effects at the VM prompt."""

    def __init__(self, names, trace, state, reset):
        self.names = names
        self.trace = trace
        self.state = state
        self.reset = reset
        self.commands = []
        self.travelling = {}
        self.turns = trace([])
        self.state.update((k, v) for k, _, v in model.deltas(self.turns[0]))

    def issue(self, command):
        """Refresh robot positions and observed puzzle predicates."""
        self.commands.append(command)
        self.turns = self.trace(self.commands)
        delta = {k: v for k, _, v in model.deltas(self.turns[-1])}
        self.state.update(delta)
        return delta

    def idle(self):
        """Require travel progress when all ready jobs are waiting for robots."""
        delta = self.issue("wait")
        if not any(f"parent:{actor}" in delta for actor in self.travelling):
            raise ValueError(("blocked robot travel", self.travelling))

    def step(self, node, work):
        """Defer en route actors and complete a resource only after its checks pass."""
        actor = work.actor
        name = self.names[str(actor)].lower()
        if self.state[f"parent:{actor}"] != work.room:
            if actor in self.travelling:
                return None
            self.travelling[actor] = work.room
            self.issue(f"{name},go to {self.names[str(work.room)].lower()}")
            return False
        self.travelling.pop(actor, None)
        if node == "reset":
            self.commands.extend(
                f"{name},press {self.names[str(b)].lower()} circle"
                for b in self.reset(self.turns)
            )
        if node == "exposed":
            name = f"both {name} and {self.names[str(AUDA)].lower()}"
        if work.command:
            self.issue(f"{name},{work.command}")
        missed = {k: (self.state[k], v) for k, v in work.effects if self.state[k] != v}
        if missed:
            raise ValueError((node, missed))
        return True


def plan(story: Path, solver: Path, seed: int, *, report=None) -> list[str]:
    """Solve from the release 8 story and initial VM prompt alone."""
    names, compiler = suspended.lift(solver, story)
    guards = suspended.requirements(compiler)
    ((owner, pc),) = story_goal.decode(
        story, solver, [compiler.ending], plan_study.ENDINGS["suspended"][0]
    )
    if owner != compiler.ending:
        raise ValueError("reset target mismatch")
    if report is not None:
        report["goal"] = {
            "routine": owner,
            "pc": pc,
            "handler": compiler.controls.root,
            "guards": guards.copy(),
            "writes": [w["pc"] for w in compiler.writes],
            "sites": compiler.sites,
        }
    trace = partial(panel.replay_trace, solver, story, seed)
    state = {k: v["initial"] for k, v in compiler.memory.fields.items()}
    reset = partial(
        suspended.reset, compiler, story.read_bytes(), verb=guards.pop(compiler.action)
    )
    crew = Crew(names, trace, state, reset)
    graph = task_plan.schedule(repairs(story, solver, guards, state), "reset")
    task_plan.execute(
        graph,
        crew,
        crew.step,
        priority=lambda name, _op, depth: (name != "climate", -depth),
        report=report,
    )
    return crew.commands

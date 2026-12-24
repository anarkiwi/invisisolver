"""Ground Suspended release 8 repairs and solve the live reset handler."""

from dataclasses import dataclass
from functools import partial
from pathlib import Path

from tools import (
    dispatch,
    robot_parts,
    exchange,
    model,
    panel,
    suspended,
    task_plan,
    story_goal,
    plan_study,
)

WHIZ, POET, AUDA, SENSA, IRIS = 144, 146, 149, 152, 158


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


def tools(state, actor, precision, replacements):
    """Acquire the grasper and the carrier of any missing parts."""
    tool = robot_parts.number(precision)
    store = state[f"parent:{tool}"]
    effects = [parent(tool, actor)]
    if replacements:
        (carrier,) = {state[f"parent:{obj}"] for obj in replacements}
        effects.append(parent(carrier, actor))
    command = "take container and grasper" if replacements else "take grasper"
    yield job("tools", set(), actor, store, command, *effects)
    yield job("precision", {"tools"}, actor, store, "install grasper", (precision, 1))


def optics(state, machine, parts, chips):
    """Require a panel exchange only for missing vision components."""
    panel_id = state[f"child:{IRIS}"]
    opened, actor, precision, vision, needed = parts.optics(panel_id)
    installed = {
        robot_parts.number(k)
        for k, v in state.items()
        if k.startswith("parent:") and v == panel_id
    }
    missing = set() if state[vision] else needed - installed
    if chips or missing or not (state[vision] or state[opened]):
        yield from tools(state, actor, precision, missing.union(chips))
    if state[vision]:
        return actor, set()
    yield job("iris at machine", set(), IRIS, machine, "")
    ready = {"iris at machine"}
    if not state[opened]:
        yield job(
            "panel open",
            ready | {"precision"},
            actor,
            machine,
            "open panel",
            (opened, 1),
        )
        ready = {"panel open"}
    if missing:
        (replacement,) = missing
        (damaged,) = installed - needed
        yield job(
            "optics",
            ready if not state[opened] else ready | {"precision"},
            actor,
            machine,
            f"replace {parts.code(damaged,'cx')} device with {parts.code(replacement,'rx')} ic",
            parent(replacement, panel_id),
        )
        ready = {"optics"}
    yield job("vision", ready, actor, machine, "close panel", (opened, 0), (vision, 1))
    return actor, {"vision"}


def insertions(state, sockets, actor, machine, parts):
    """Remove occupied chips before using the empty sockets."""
    old = [
        state[f"child:{socket}"]
        for socket in sockets.values()
        if state[f"child:{socket}"]
    ]
    ready = {"precision"}
    if old:
        chips = " and ".join(parts.code(obj, "cx") for obj in old)
        yield job(
            "sockets empty",
            ready,
            actor,
            machine,
            f"take {chips} chip",
            *(parent(obj, actor) for obj in old),
        )
        ready = {"sockets empty"}
    required = set()
    for chip, socket in sorted(sockets.items()):
        resource = f"parent:{chip}={socket}"
        required.add(resource)
        yield job(
            resource,
            ready,
            actor,
            state[f"parent:{socket}"],
            f"put {parts.code(chip,'rx')} ic in {parts.names[str(socket)].lower()}",
            parent(chip, socket),
        )
    return required


def hardware(state, device, spares, fuse, parts):
    """Regress chip replacements from the power and vision handlers."""
    machine = state[f"parent:{device}"]
    power, push, sockets = parts.power(device, fuse)
    sockets = {
        chip: socket
        for chip, socket in sockets.items()
        if state[f"parent:{chip}"] != socket
    }
    actor, required = yield from optics(state, machine, parts, sockets)
    required.update((yield from insertions(state, sockets, actor, machine, parts)))
    yield job("power", required, IRIS, machine, push, (power, 1))
    if not spares:
        return "power"
    yield job("isolated", {"power"}, IRIS, machine, "get fuse", parent(fuse, IRIS))
    yield job(
        "fuse seated",
        {"isolated"} | spares,
        IRIS,
        machine,
        "put fuse in machine",
        parent(fuse, device),
    )
    return "fuse seated"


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
    wires = {
        k: v
        for k, v in sorted(guards.items())
        if k.startswith("global:") and state[k] != v
    }
    data = story.read_bytes()
    fields = suspended.inventory(data)
    ir, roots = dispatch.expand(solver, story, data, fields, ["--handlers"])
    ready = yield from hardware(
        state,
        machine,
        {f"wire:{wire}" for wire in wires.values() if home(wire) == machine},
        robot_parts.number(key),
        robot_parts.Parts(data, ir, roots, fields),
    )
    yield from instruments(home)
    if any(home(wire) != machine for wire in wires.values()):
        yield from salvage(home)
    render = partial(exchange.command, data, fields, ir)
    required = yield from cables(home, wires, state, render, machine)
    yield job("reset", required | {ready, "transmitter"}, IRIS, home(machine), "")


def cables(home, wires, state, render, machine):
    """Bind the spare wire to isolation and the salvaged wire to the cutter."""
    required = set()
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
    return required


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

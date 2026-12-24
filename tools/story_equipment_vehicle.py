"""Regress a hidden cargo transfer through a selectable vehicle relocation."""

from dataclasses import dataclass
import subprocess

import networkx as nx

from tools import finite_plan, location_ir, model, panel, victory_slice


def field(value):
    """Resolve a global operand."""
    return f"global:{value.get('global',{}).get('slot')}"


def guards(fn, pc):
    """Read controlling predicates at a side effect."""
    return [victory_slice.predicate(fn, *g) for g in fn["guards"].get(str(pc), ())]


def action(compiler, fn, pc):
    """Find literal action alternatives of a parser dispatch."""
    for key, values, yes in guards(fn, pc):
        if yes and compiler.roles.get(key) == "action":
            yield from values


def properties(index, root):
    """Resolve the concrete property receiver."""
    for label in index.roots[root]:
        if label.startswith("property:"):
            yield int(label.split(":")[1])


def formats(compiler, actions, direct):
    """Bind a binary template retaining the runtime argument."""
    for code in actions:
        for row in compiler.templates[code]:
            template = row["template"]
            if template and "<direct>" in template and "<indirect>" in template:
                yield template.replace("<direct>", direct)


@dataclass
class Cargo:
    """A pair of reversible hidden-custody actions sharing a state variable."""

    item: int
    vehicle: int
    latch: str
    hide: str
    expose: str


def cargo(table, key):
    """Identify a removal on a fixture and its inverse acquisition."""
    compiler = table.compiler
    item = int(key.split(":")[1])
    for row in compiler.rules:
        if row["effects"].get(key) != 0:
            continue
        rule = finite_plan.Relation(row)
        receiver = location_ir.positive(rule, "indirect")
        if len(receiver) != 1 or location_ir.positive(rule, "direct") != [item]:
            continue
        vehicle = compiler.initial[f"parent:{receiver[0]}"]
        hide = compiler.render(rule, vehicle, [item], receiver)
        if not hide or not vehicle:
            continue
        for arc in table.arcs:
            if (
                arc.rule.get("routine") != row["routine"]
                or arc.rule.get("effects", {}).get(key) != compiler.player
                or not arc.commands
            ):
                continue
            for test in arc.rule["guards"]:
                if test[0] in row["effects"] and finite_plan.matches(
                    row["effects"][test[0]], test
                ):
                    yield Cargo(item, vehicle, test[0], hide[0], arc.commands[0])


def modes(compiler, box):
    """Match a latch guard with a vehicle location and a dynamically assigned mode."""
    vehicle = f"parent:{box.vehicle}"
    for root, fn in compiler.index.functions.items():
        for effect in fn["effects"]:
            if not isinstance(effect["op"], dict) or "store_global" not in effect["op"]:
                continue
            mode = f"global:{effect['op']['store_global']}"
            selector = field(effect["args"][0])
            if selector not in compiler.initial:
                continue
            for site in fn["effects"]:
                tests = guards(fn, site["pc"])
                conditions = {k: vs[0] for k, vs, p in tests if p and len(vs) == 1}
                if mode not in conditions or vehicle not in conditions:
                    continue
                if any(
                    k == box.latch
                    and not finite_plan.matches(compiler.initial[k], (k, vs, p))
                    for k, vs, p in tests
                ):
                    yield root, mode, selector, conditions[mode]
                    break


def setters(compiler, box, selector):
    """Bind a numeric control assigning the selected mode."""
    index = compiler.index
    for site, value in index.writers[selector]:
        if "global" not in value:
            continue
        root, effect, _ = index.sites[site]
        fn = index.functions[root]
        for obj in properties(index, root):
            if compiler.initial[f"parent:{obj}"] == box.vehicle:
                noun = compiler.lexicon[1][obj][0]
                yield from formats(compiler, action(compiler, fn, effect["pc"]), noun)


def triggers(compiler, room, target):
    """Find an actuator calling the relocating helper."""
    index = compiler.index
    for root, fn in index.functions.items():
        for effect in fn["effects"]:
            if effect["op"] != "call" or effect["args"][0].get("word") != target // 2:
                continue
            actions = list(action(compiler, fn, effect["pc"]))
            for obj in properties(index, root):
                if compiler.initial[f"parent:{obj}"] == room:
                    yield from compiler.render(
                        finite_plan.Relation({"actions": actions}),
                        room,
                        [obj],
                        [],
                    )


def translation(compiler, vehicle, noun):
    """Infer the directional action writing a mobile fixture's parent to HERE."""
    index = compiler.index
    for site, value in index.writers[f"parent:{vehicle}"]:
        if field(value) == location_ir.HERE:
            root, effect, _ = index.sites[site]
            yield from formats(
                compiler, action(compiler, index.functions[root], effect["pc"]), noun
            )


@dataclass
class Controller:
    """Input operations needed to drive a mobile fixture."""

    mode: str
    setting: int
    dial: str
    activate: str
    move: str
    enter: str
    leave: str


def controllers(table, box):
    """Join command bindings sharing the same physical vehicle."""
    compiler = table.compiler
    enter = next(
        (
            a.commands[0]
            for a in table.arcs
            if a.commands
            and a.source == a.target
            and a.rule.get("effects", {}).get(compiler.actor) == box.vehicle
        ),
        None,
    )
    if not enter:
        return
    noun = enter.split(" ", 1)[-1]
    leave = next(
        (
            r["template"].replace("<direct>", noun)
            for f in compiler.forms
            for r in f["templates"]
            if r["template"] == "disemb <direct>"
        ),
        None,
    )
    move = min(translation(compiler, box.vehicle, noun), key=len, default=None)
    if not move or not leave:
        return
    for root, mode, selector, setting in modes(compiler, box):
        dial = min(setters(compiler, box, selector), key=len, default=None)
        activate = next(triggers(compiler, box.vehicle, root), None)
        if dial and activate:
            yield Controller(mode, setting, dial, activate, move, enter, leave)


def network(table):
    """Keep directed exits with parser direction codes and door preconditions."""
    graph = nx.DiGraph()
    compiler = table.compiler
    for arc in table.arcs:
        if (
            arc.source == arc.target
            or not arc.commands
            or graph.has_edge(arc.source, arc.target)
        ):
            continue
        direction = arc.rule.get("exit", "").split(":")[-1]
        if direction not in compiler.directions:
            continue
        graph.add_edge(
            arc.source,
            arc.target,
            arc=arc,
            direction=compiler.directions[direction][-1],
        )
    return graph


class Session:
    """Maintain a VM-confirmed route through changing room maps."""

    def __init__(self, args, table, commands):
        self.args = args
        self.table = table
        self.graph = network(table)
        self.commands = list(commands)
        self.state = table.initial.copy()
        self.issue()

    def issue(self, *commands):
        """Replay from boot to retain all scheduled effects."""
        self.commands.extend(commands)
        args = self.args
        turns = panel.replay_trace(args.solver, args.story, args.seed, self.commands)
        self.state.update((k, v) for turn in turns for k, _, v in model.deltas(turn))

    def route(self, destination):
        """Choose a shortest route in the current physical layout."""
        start = self.state[location_ir.HERE]
        return [
            self.graph[s][t]
            for s, t in nx.utils.pairwise(
                nx.shortest_path(self.graph, start, destination)
            )
        ]

    def prepare(self, arc):
        """Open a blocking door at the first enabled prompt."""
        compiler = self.table.compiler
        for test in arc.rule["guards"]:
            key = test[0]
            if not key.startswith("attribute:") or finite_plan.matches(
                self.state[key], test
            ):
                continue
            obj = int(key.split(":")[1])
            if obj not in compiler.doors:
                continue
            command = next(
                a.commands[0]
                for a in self.table.arcs
                if a.commands
                and a.rule.get("effects", {}).get(key) == 1
                and a.source == a.target
            )
            words = compiler.lexicon[2].get(obj, ())
            if words:
                command = (
                    command.split(" ")[0]
                    + " "
                    + words[0]
                    + " "
                    + compiler.lexicon[1][obj][0]
                )
            for _ in range(self.args.wait_limit):
                self.issue(command)
                if finite_plan.matches(self.state[key], test):
                    break
            else:
                raise ValueError("blocked door")

    def travel(self, destination, move=None):
        """Rebind directions to an optional mobile-fixture operation."""
        for edge in self.route(destination):
            arc = edge["arc"]
            self.prepare(arc)
            cmd = (
                move.replace("<indirect>", edge["direction"])
                if move
                else arc.commands[0]
            )
            self.issue(cmd)
            if self.state[location_ir.HERE] != arc.target:
                raise ValueError("room mismatch")


def carry(session, box, control):
    """Use hidden custody while returning from an alternate controller setting."""
    compiler = session.table.compiler
    state = session.state
    actor = compiler.actor
    target = f"parent:{box.vehicle}"
    original = state[control.mode]
    (site,) = compiler.homes(box.item)
    session.travel(state[target])
    session.travel(site, control.move)
    session.issue(
        control.enter,
        control.dial.replace("<indirect>", str(control.setting)),
        control.activate,
    )
    if state[control.mode] != control.setting:
        raise ValueError("selector failed")
    route = session.route(state[target])
    if route:
        session.prepare(route[0]["arc"])
    take = finite_plan.Relation({"actions": sorted(compiler.take)})
    session.issue(*compiler.render(take, state[location_ir.HERE], [box.item], []))
    session.travel(state[target])
    session.issue(
        box.hide,
        control.enter,
        control.dial.replace("<indirect>", str(original)),
        control.activate,
    )
    if state[actor] == box.vehicle:
        session.issue(control.leave)
    session.issue(box.expose)
    return site


def recover(args, table, commands, goals):
    """Verify all prior inventory after a phase-changing transport."""
    session = Session(args, table, commands)
    for key, values, positive in goals:
        if not key.startswith("parent:") or finite_plan.matches(
            session.state[key], (key, values, positive)
        ):
            continue
        for box in cargo(table, key):
            for controller in controllers(table, box):
                site = carry(session, box, controller)
                session.travel(site)
                if any(session.state[k] == site for k, _, _ in goals):
                    template = min(
                        (
                            r["template"]
                            for n in table.compiler.take
                            for r in table.compiler.templates[n]
                            if r["template"]
                            and "<direct>" in r["template"]
                            and "<indirect>" not in r["template"]
                        ),
                        key=len,
                    )
                    session.issue(template.replace("<direct>", "all"))
                if finite_plan.satisfies(finite_plan.normalize(goals), session.state):
                    return session.commands
    return None


def extend(args, table, commands, goals):
    """Discard speculative detours whose transport or replay is invalid."""
    try:
        return recover(args, table, commands, goals) or commands
    except (
        ValueError,
        StopIteration,
        nx.NetworkXException,
        subprocess.CalledProcessError,
    ):
        return commands

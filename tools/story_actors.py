"""Compile actor-directed jobs from object handlers and dispatch from a fresh VM."""

from collections import defaultdict
from dataclasses import dataclass
from functools import cached_property

import networkx as nx
from tools import model, producers, story_calls, task_plan, transitions
from tools.panel import replay_trace


def number(key):
    """Object or global index of a concrete field."""
    return int(key.split(":")[1])


def parent(obj):
    """A containment field."""
    return f"parent:{obj}"


def slot(arg):
    """Reference to a global operand."""
    if "global" in arg:
        return f"global:{arg['global']['slot']}"
    return None


def receivers(index, root):
    """Objects dispatching through this handler."""
    return sorted({number(k) for k in index.roots[root] if k.startswith("property:")})


def positive(tests, key):
    """Finite literal constraints on a single field."""
    return [v for k, vs, yes in tests if k == key and yes for v in vs]


def guarded(fn):
    """Return each action effect alongside its control conditions."""
    for effect in fn["effects"]:
        yield effect, story_calls.guards(fn, effect["pc"])


def grammar_moves(index, root):
    """Object transfers in a grammar routine and its immediate helpers."""
    fn = index.functions.get(root, {})
    calls = {
        e["args"][0].get("word", 0) * 2
        for e in fn.get("effects", ())
        if e["op"] == "call"
    }
    for routine in [root, *sorted(calls)]:
        body = index.functions.get(routine, {})
        for effect in body.get("effects", ()):
            if effect["op"] == "move":
                obj, dest = effect["args"]
                read = body["defs"].get(str(dest.get("ref")), {})
                yield slot(obj), slot(dest), (
                    slot(read["args"][0]) if read.get("op") == "parent" else None
                )


def transfer_actions(index, roles, forms):
    """Classify grammatical transfers by source, destination and argument arity."""
    direct, indirect, actor = (roles[k] for k in ("direct", "indirect", "actor"))
    for form in forms:
        changes = set(grammar_moves(index, form["routine"]))
        local = index.functions.get(form["routine"], {}).get("effects", ())
        if form["arity"] == 1:
            if (direct, actor, None) in changes:
                yield "acquire", form["action"]
            if (direct, None, actor) in changes and any(
                e["op"] == "clear_attribute" and slot(e["args"][0]) == direct
                for e in local
            ):
                yield "release", form["action"]
            if any(e["op"] == "move" for e in local) and any(
                src == actor and dst and dst not in roles.values()
                for src, dst, _ in changes
            ):
                yield "exit", form["action"]
        if form["arity"] == 2:
            if (direct, indirect, None) in changes:
                yield "insert", form["action"]
            if (direct, actor, None) in changes and (indirect, None, direct) in changes:
                yield "exchange", form["action"]


@dataclass
class Job:
    """One addressed operation with observable completion conditions."""

    actor: int
    room: int
    command: str
    effects: dict
    helper: int = 0


class World:  # pylint: disable=too-many-instance-attributes
    """Join the grammar, object dispatch and actor-specific state."""

    def __init__(self, args, exc):
        self.args = args
        self.index = exc.index
        self.names = {int(k): v.lower() for k, v in exc.ir["objects"].items()}
        self.grammar = exc.ir["grammar"]
        self.lexicon = producers.object_vocabulary(
            args.story.read_bytes(), tuple(exc.ir["objects"].items())
        )
        self.state = {key: field["initial"] for key, field in self.index.fields.items()}
        self.commands = []
        self.update()
        self.actors = {number(k) for k in exc.actors if self.state[k]}
        self.roles = {role: k for k, role in self.index.roles.items()}
        self.roles["actor"] = self.actor_slot()
        self.jobs = nx.DiGraph()
        self.trips = {}

    @cached_property
    def transfers(self):
        """Unique actor and object transfers bound from the parser routines."""
        return dict(transfer_actions(self.index, self.roles, self.grammar["forms"]))

    def actor_slot(self):
        """Find a common global compared with each handler's own receiver."""
        matches = defaultdict(set)
        for root, fn in self.index.functions.items():
            actors = self.actors.intersection(receivers(self.index, root))
            if not actors:
                continue
            for expr in fn["defs"].values():
                if expr["op"] == "eq_any":
                    arg, *values = expr["args"]
                    if slot(arg):
                        matches[slot(arg)].update(
                            actors.intersection(v.get("word") for v in values)
                        )
        return next(key for key, objects in matches.items() if objects == self.actors)

    def update(self):
        """Read a prompt including outstanding asynchronous movements."""
        args = self.args
        turns = replay_trace(args.solver, args.story, args.seed, self.commands)
        self.state.update((k, v) for k, _, v in model.deltas(turns[-1]))

    def home(self, obj):
        """Immediate container in the current state."""
        return self.state[parent(obj)]

    @cached_property
    def routes(self):
        """Resolve direct room exits independently of conditional links."""
        graph = nx.Graph()
        for k, v in self.state.items():
            if (
                k.startswith("property:")
                and k.split(":")[2] in self.grammar["directions"]
                and v in self.names
            ):
                graph.add_edge(number(k), v)
        return graph

    def closest(self, actors, room):
        """Assign an available actor that can reach the site via ordinary exits."""
        paths = nx.single_source_shortest_path_length(self.routes, room)
        return min(
            (a for a in actors if self.home(a) in paths),
            key=lambda a: (paths[self.home(a)], a),
        )

    def form(self, root):
        """Resolve a direct command routine to its parser action."""
        return next(r["action"] for r in self.grammar["forms"] if r["routine"] == root)

    def action(self, template):
        """Identify a common parser operation from a grammar production."""
        return next(
            a
            for a, rows in self.index.actions.items()
            if any(t["template"] == template for t in rows)
        )

    def phrase(self, obj, qualify=False):
        """Distinguish similar objects with the label or a unique adjective."""
        _, nouns, mods = self.lexicon
        label = self.names[obj].split()
        head = next(
            (noun for noun in nouns[obj] if label and label[-1].startswith(noun)),
            nouns[obj][0],
        )
        if not label:
            head = min(
                nouns[obj],
                key=lambda noun: (
                    sum(noun in row for row in nouns.values()),
                    len(noun),
                ),
            )
        if not qualify:
            return head
        peers = [i for i, row in nouns.items() if i != obj and head in row]
        unique = [
            a for a in mods.get(obj, ()) if all(a not in mods.get(i, ()) for i in peers)
        ]
        if not unique:
            return head
        adj = next(
            (a for a in unique if any(token.startswith(a) for token in label)),
            unique[0],
        )
        return f"{adj} {head}"

    def render(self, action, direct, indirect=None):
        """Instantiate a grammar template with the requested number of arguments."""
        choices = [
            r
            for r in self.index.actions[action]
            if r["template"]
            and ("<indirect>" in r["template"]) == (indirect is not None)
        ]
        template = min(
            choices,
            key=lambda t: (
                not t["syntax"][6] if indirect else False,
                len(t["template"].split()),
                len(t["template"]),
            ),
        )["template"]
        return template.replace("<direct>", direct).replace(
            "<indirect>", indirect or ""
        )

    def job(self, actor, room, command="", effects=None, after=()):
        """Record a work site with its enabling tasks."""
        actor, helper = actor if isinstance(actor, tuple) else (actor, 0)
        i = len(self.jobs)
        self.jobs.add_node(
            i, operation=Job(actor, room, command, effects or {}, helper)
        )
        self.jobs.add_edges_from((j, i) for j in after)
        return i

    def take(self, actor, room, obj, after=(), qualify=False):
        """Acquire a resource through its grammar pickup binding."""
        cmd = self.render(self.transfers["acquire"], self.phrase(obj, qualify))
        return self.job(actor, room, cmd, {parent(obj): actor}, after)

    def issue(self, cmd):
        """Advance one command and observe its effects."""
        if len(self.commands) >= self.args.limit:
            raise ValueError("actor plan exceeded command bound")
        self.commands.append(cmd)
        self.update()

    def idle(self):
        """Wait only while a pending movement advances."""
        before = {a: self.home(a) for a in self.trips}
        self.issue(self.render(self.action("wait"), ""))
        if all(self.home(a) == old for a, old in before.items()):
            raise ValueError(("stalled travel", self.trips, before))

    def step(self, _, job):
        """Interleave ready operations while other actors travel."""
        actor = job.actor
        name = self.names[actor]
        if self.home(actor) != job.room:
            if actor in self.trips and not self.routes.has_edge(
                self.home(actor), job.room
            ):
                return None
            self.trips[actor] = job.room
            self.issue(
                name
                + ","
                + self.render(self.action("go to <direct>"), self.names[job.room])
            )
            return False
        self.trips.pop(actor, None)
        if job.helper:
            name = f"both {name} and {self.names[job.helper]}"
        if job.command:
            self.issue(f"{name},{job.command}")
        if not job.effects.items() <= self.state.items():
            raise ValueError((job, {k: self.state[k] for k in job.effects}))
        return True

    def run(self):
        """Give ready jobs on the longest chain priority."""
        task_plan.execute(
            self.jobs,
            self,
            self.step,
            priority=lambda name, _job, depth: (
                not self.jobs.nodes[name].get("urgent"),
                -depth,
            ),
        )


@dataclass
class Handler:
    """Literal handler binding for a requested change."""

    root: int
    receiver: int
    action: int
    tests: list


def handler(world, key, value):
    """Locate a dispatcher supplying the requested visible assignment."""
    for site, result in world.index.writers[key]:
        if result.get("word") != value:
            continue
        root, effect, _ = world.index.sites[site]
        tests = story_calls.guards(world.index.functions[root], effect["pc"])
        objects = receivers(world.index, root)
        actions = positive(tests, world.roles["action"])
        if actions and objects:
            return Handler(root, objects[0], actions[0], tests)
    raise ValueError(("no handler", key, value))


def attributes(world, obj, bit):
    """Initially set bits that can be cleared by an object dispatch."""
    for key, value in world.state.items():
        if (
            value
            and key.startswith(f"attribute:{obj}:")
            and (bit is None or key.endswith(f":{bit}"))
        ):
            if any(v.get("word") == 0 for _, v in world.index.writers[key]):
                yield key


def placements(tests):
    """Concrete object placements enabling the requested action."""
    return {
        number(k): vs[0]
        for k, vs, yes in tests
        if yes and len(vs) == 1 and k and k.startswith("parent:") and "*" not in k
    }


def exchange(world, key, old):
    """Find the binary command that writes the replacement object argument."""
    for site, value in world.index.writers[key]:
        if slot(value) != world.roles["indirect"]:
            continue
        root, effect, _ = world.index.sites[site]
        tests = story_calls.guards(world.index.functions[root], effect["pc"])
        if world.home(old) in positive(tests, "parent:*"):
            return world.form(root)
    raise ValueError(("no substitution", key))


def controls(world, caller):
    """Match caller-local flag writes to direct-object comparisons with mutable selectors."""
    fn = world.index.functions[caller["routine"]]
    tests = story_calls.guards(fn, caller["pc"])
    verb = positive(tests, world.roles["action"])[0]
    targets = {k for k, vs, yes in tests if not yes and vs == [0]}
    fields = []
    for e, _ in guarded(fn):
        if transitions.location(e) not in targets:
            continue
        for pc, truth in fn["guards"].get(str(e["pc"]), ()):
            atom = fn["tests"][str(pc)]["value"]
            expr = fn["defs"].get(str(atom.get("ref")), {})
            if (
                truth
                and expr.get("op") == "eq_any"
                and slot(expr["args"][0]) == world.roles["direct"]
                and slot(expr["args"][1])
            ):
                fields.append(slot(expr["args"][1]))
    return verb, fields


def initialize(world, fields):
    """Trace duplicate selectors to their initializer and external trigger."""
    roots = {
        world.index.sites[site][0] for k in fields for site, _ in world.index.writers[k]
    }
    for root, fn in world.index.functions.items():
        for e, tests in guarded(fn):
            if e["op"] != "call" or e["args"][0].get("word", 0) * 2 not in roots:
                continue
            if world.transfers["acquire"] in positive(tests, world.roles["action"]):
                return receivers(world.index, root)[0]
    raise ValueError("no selector initializer")


def bridge(world, item):
    """Join a two-room transfer guard to the command installing a portable crossing."""
    for site, _ in world.index.writers[parent(item)]:
        root, effect, _ = world.index.sites[site]
        fn = world.index.functions[root]
        tests = story_calls.guards(fn, effect["pc"])
        if item not in positive(tests, world.roles["direct"]):
            continue
        for _, guards in guarded(fn):
            for _, pair, yes in guards:
                if yes and len(pair) == 2 and all(v in world.routes for v in pair):
                    return (
                        pair,
                        positive(tests, world.roles["action"])[0],
                        receivers(world.index, root)[0],
                    )
    raise ValueError("no crossing")


def restrictions(world, shelf):
    """Find globals comparing the actor's property to a pickup precondition."""
    get = world.transfers["acquire"]
    for form in world.grammar["forms"]:
        if form["action"] != get or not form["preaction"]:
            continue
        fn = world.index.functions[form["preaction"]]
        if not any(shelf in positive(tests, "parent:*") for _, tests in guarded(fn)):
            continue
        for expr in fn["defs"].values():
            if expr["op"] != "eq_any" or "ref" not in expr["args"][1]:
                continue
            read = fn["defs"][str(expr["args"][1]["ref"])]
            if (
                read["op"] == "property"
                and slot(read["args"][0]) == world.roles["actor"]
            ):
                yield slot(expr["args"][0])


def foothold(world, shelf):
    """Trace an actor-property check at pickup to its furnishing."""
    for key in restrictions(world, shelf):
        for site, value in world.index.writers[key]:
            root, effect, _ = world.index.sites[site]
            objects = receivers(world.index, root)
            if objects and "ref" in value:
                tests = story_calls.guards(world.index.functions[root], effect["pc"])
                return objects[0], positive(tests, world.roles["action"])[0]
    raise ValueError("no support for restricted pickup")


def implement(world, obj):
    """Recover the actor-held instrument required to clear an acquisition blocker."""
    get = world.transfers["acquire"]
    for root, fn in world.index.functions.items():
        if obj not in receivers(world.index, root):
            continue
        for _, tests in guarded(fn):
            if get in positive(tests, world.roles["action"]):
                for key, values, yes in tests:
                    if (
                        yes
                        and key
                        and key.startswith(f"attribute:{obj}:")
                        and values == [0]
                    ):
                        return instrument(world, key, obj)
    raise ValueError("no pickup blocker")


def instrument(world, key, obj):
    """Match a wildcard bit assignment and its indirect argument guard."""
    pattern = key.replace(f":{obj}:", ":*:")
    for site, v in world.index.writers[pattern]:
        root, effect, _ = world.index.sites[site]
        if v.get("word") != 1 or not world.index.roots[root]:
            continue
        fn = world.index.functions[root]
        tests = story_calls.guards(fn, effect["pc"])
        if not any(k == world.roles["indirect"] for k, _, _ in tests):
            continue
        for expr in fn["defs"].values():
            if (
                expr["op"] == "eq_any"
                and slot(expr["args"][0]) == world.roles["indirect"]
            ):
                tool = expr["args"][1].get("word")
                if tool in world.names:
                    return key, world.form(root), tool
    raise ValueError("missing instrument")


def drift(world):
    """Find a control table input feeding an increasing subtractive disturbance."""
    for root, fn in world.index.functions.items():
        for expr in fn["defs"].values():
            if (
                expr["op"] != "sub"
                or "result" not in expr["args"][0]
                or not slot(expr["args"][1])
            ):
                continue
            call = world.index.sites[f"{root}:{expr['args'][0]['result']}"][1]
            for arg in call["args"]:
                read = fn["defs"].get(str(arg.get("ref")), {})
                if (
                    read.get("op") == "word_at"
                    and "word" in read["args"][1]
                    and slot(read["args"][0])
                ):
                    yield number(slot(read["args"][0])), read["args"][1]["word"]


def regulator(world):
    """Bind a writable indexed input to its parser object and legal upper limit."""
    for table, index in drift(world):
        for site, v in world.index.writers[f"array:{table}:*:2"]:
            root, effect, _ = world.index.sites[site]
            fn = world.index.functions[root]
            load = fn["defs"].get(str(effect["args"][1].get("ref")), {})
            if load.get("op") != "property" or not slot(v):
                continue
            prop = load["args"][1]["word"]
            for expr in fn["defs"].values():
                if (
                    expr["op"] == "signed_gt"
                    and slot(expr["args"][0]) == slot(v)
                    and "word" in expr["args"][1]
                ):
                    obj = next(
                        i
                        for i in world.names
                        if world.state.get(f"property:{i}:{prop}") == index
                    )
                    return world.form(root), obj, expr["args"][1]["word"]
    raise ValueError("no indexed control")


def vehicle(world, destination):
    """Locate an actor-transfer routine transporting a carrier between components."""
    for root, fn in world.index.functions.items():
        moves = [e["args"] for e in fn["effects"] if e["op"] == "move"]
        if not any(
            slot(a) == world.roles["actor"] and slot(b) == world.roles["direct"]
            for a, b in moves
        ):
            continue
        for obj, loc in moves:
            if (
                not slot(loc)
                or "word" not in obj
                or not any(
                    transitions.location(e) == slot(loc)
                    and transitions.update(e).get("word") == world.home(obj["word"])
                    for e in fn["effects"]
                )
            ):
                continue
            for e in fn["effects"]:
                if transitions.location(e) == slot(loc) and transitions.update(e).get(
                    "word"
                ) in nx.node_connected_component(world.routes, destination):
                    return obj["word"], world.form(root), transitions.update(e)["word"]
    raise ValueError("no inter-component route")


def access(world, actor, tool):
    """Use the same furnishing at a crossing and a remote pickup."""
    support, mount = foothold(world, world.home(tool))
    remote = world.home(world.home(tool))
    pair, action, fixture = bridge(world, support)
    near, far = sorted(pair, key=lambda r: nx.has_path(world.routes, r, remote))
    cmd = world.render(action, world.phrase(support), world.phrase(fixture))
    step = world.take(actor, world.home(support), support)
    step = world.job(actor, near, cmd, {parent(support): near}, [step])
    step = world.take(actor, far, support, [step])
    drop = world.render(world.transfers["release"], world.phrase(support))
    step = world.job(actor, remote, drop, {parent(support): remote}, [step])
    step = world.job(
        actor, remote, world.render(mount, world.phrase(support)), after=[step]
    )
    step = world.take(actor, remote, tool, [step])
    step = world.take(actor, remote, support, [step])
    return world.job(actor, far, cmd, {parent(support): far}, [step])


def collective(world, role, hidden, room):
    """Join a collective handler to the control enabling the collective action."""
    actor, assistant, arrive, help_at = role
    reveal = handler(world, hidden, 0)
    key = required_bit(reveal, hidden)
    switch = handler(world, key, 1)
    invisible = next(attributes(world, switch.receiver, hidden.split(":")[-1]))
    inspect = handler(world, invisible, 0)
    blocker = positive(reveal.tests, world.roles["direct"])[0]
    see = world.job(
        actor,
        room,
        world.render(inspect.action, world.phrase(inspect.receiver)),
        {invisible: 0},
        [arrive],
    )
    see = world.job(
        actor,
        room,
        world.render(switch.action, world.phrase(switch.receiver)),
        {key: 1},
        [see],
    )
    return world.job(
        (actor, assistant),
        room,
        world.render(reveal.action, world.phrase(blocker)),
        {hidden: 0},
        [see, help_at],
    )


def required_bit(reveal, hidden):
    """Identify the attribute blocking a visibility change."""
    return next(
        k
        for k, vs, yes in reveal.tests
        if yes and k and k.startswith("attribute:") and vs == [1] and k != hidden
    )


def expose(world, available, obj, hidden):
    """Assign the specialist and a second actor brought in over the crossing."""
    key = required_bit(handler(world, hidden, 0), hidden)
    actor = positive(handler(world, key, 1).tests, world.roles["actor"])[0]
    available.remove(actor)
    room = world.home(obj)
    field, action, tool = implement(world, obj)
    restore = access(world, actor, tool)
    arrive = world.job(actor, room, after=[restore])
    assistant = next(
        a
        for a in sorted(available)
        if not nx.has_path(world.routes, room, world.home(a))
    )
    available.remove(assistant)
    help_at = world.job(assistant, room, after=[restore])
    uncover = collective(world, (actor, assistant, arrive, help_at), hidden, room)
    uncover = world.job(
        actor,
        room,
        world.render(action, world.phrase(obj), world.phrase(tool)),
        {field: 1},
        [uncover],
    )
    return actor, world.take(actor, room, obj, [uncover]), restore


def calibrate(world, actor, room, panel, armed):
    """Regress an actor's capability through its component-handler postconditions."""
    owner = world.home(panel)
    arrive = world.job(owner, room)
    for key, value in world.state.items():
        if not key.startswith(f"attribute:{panel}:") or value:
            continue
        for site, v in world.index.writers[key]:
            root, _, _ = world.index.sites[site]
            if panel not in receivers(world.index, root) or v.get("word") != 1:
                continue
            action = handler(world, key, 1).action
            opened = world.job(
                actor,
                room,
                world.render(action, world.phrase(panel)),
                {key: 1},
                [arrive, armed],
            )
            return restore_capability(world, root, panel, opened)
    return armed


def restore_capability(world, root, panel, opened):
    """Pair displaced and missing components before the capability setter."""
    job = world.jobs.nodes[opened]["operation"]
    present = {i for i in world.names if world.home(i) == panel}
    for effect, tests in guarded(world.index.functions[root]):
        desired = {i for i, d in placements(tests).items() if d == panel}
        if not desired or transitions.update(effect) != {"word": 1}:
            continue
        ready = opened
        for old, new in zip(
            sorted(present - desired), sorted(desired - present), strict=True
        ):
            cmd = world.render(
                world.transfers["exchange"],
                world.phrase(old, True),
                world.phrase(new, True),
            )
            ready = world.job(job.actor, job.room, cmd, {parent(new): panel}, [ready])
        close = positive(tests, world.roles["action"])[0]
        return world.job(
            job.actor,
            job.room,
            world.render(close, world.phrase(panel)),
            {transitions.location(effect): 1},
            [ready],
        )
    raise ValueError("missing capability setter")


def prepare(world, available, parts, room):
    """Acquire a common parts carrier and the required specialist tool."""
    (carrier,) = {world.home(i) for i in parts}
    panel, actor, tool, attr = service(world, parts)
    available.remove(actor)
    store = world.home(carrier)
    take = world.render(
        world.transfers["acquire"],
        world.phrase(carrier) + " and " + world.phrase(tool),
    )
    picked = world.job(
        actor, store, take, {parent(tool): actor, parent(carrier): actor}
    )
    action = next(
        world.form(world.index.sites[site][0])
        for site, v in world.index.writers[f"attribute:*:{attr.split(':')[-1]}"]
        if v.get("word") == 1
    )
    armed = world.job(
        actor, store, world.render(action, world.phrase(tool)), {attr: 1}, [picked]
    )
    return actor, calibrate(world, actor, room, panel, armed)


def install(world, available, room, parts):
    """Empty occupied destinations before independent component insertions."""
    if not parts:
        return []
    actor, ready = prepare(world, available, parts, room)
    old = [
        world.state[f"child:{d}"] for d in parts.values() if world.state[f"child:{d}"]
    ]
    if old:
        clear = world.render(
            world.transfers["acquire"],
            " and ".join(world.phrase(i, True) for i in old),
        )
        ready = world.job(actor, room, clear, {parent(i): actor for i in old}, [ready])
    put = world.transfers["insert"]
    return [
        world.job(
            actor,
            room,
            world.render(put, world.phrase(i, True), world.phrase(d, True)),
            {parent(i): d},
            [ready],
        )
        for i, d in parts.items()
    ]


def interlock(world, obj, action):
    """Find a placement blocking pickup that must be restored for the final handler."""
    for root, fn in world.index.functions.items():
        if obj not in receivers(world.index, root):
            continue
        for _, tests in guarded(fn):
            if world.transfers["acquire"] in positive(tests, world.roles["action"]):
                for item, dest in placements(tests).items():
                    if item != obj and placements(action.tests).get(item) == dest:
                        return item, dest
    raise ValueError("no shared interlock")


def activate(world, available, obj, hidden):
    """Expose a held-back object and restore the access interlock."""
    reveal = handler(world, hidden, 0)
    room = world.home(reveal.receiver)
    parts = {i: d for i, d in placements(reveal.tests).items() if world.home(i) != d}
    parts = install(world, available, room, parts)
    operator = world.closest(available, room)
    available.remove(operator)
    power = world.job(
        operator,
        room,
        world.render(reveal.action, world.phrase(reveal.receiver)),
        {hidden: 0},
        parts,
    )
    lock, device = interlock(world, obj, reveal)
    isolate = world.take(operator, room, lock, [power])
    courier = world.closest(available, room)
    available.remove(courier)
    held = world.take(courier, room, obj, [isolate])
    close = world.render(
        world.transfers["insert"],
        world.phrase(lock),
        world.phrase(device),
    )
    world.job(operator, room, close, {parent(lock): device}, [held])
    return courier, held, operator


def service(world, parts):
    """Infer a specialist and enabling instrument from guarded assembly sites."""
    for root, fn in world.index.functions.items():
        if not receivers(world.index, root):
            continue
        if not any(
            world.home(i) == world.home(next(iter(parts)))
            for _, tests in guarded(fn)
            for i in placements(tests)
        ):
            continue
        for _, tests in guarded(fn):
            actors = positive(tests, world.roles["actor"])
            attrs = [
                k
                for k, vs, yes in tests
                if k and k.startswith("attribute:") and yes and vs == [1]
            ]
            if (
                actors
                and attrs
                and world.home(receivers(world.index, root)[0]) in world.actors
            ):
                return (
                    receivers(world.index, root)[0],
                    actors[0],
                    number(attrs[0]),
                    attrs[0],
                )
    raise ValueError("no specialist")


def stabilize(world, free):
    """Prioritize a bounded control counteracting a continuing disturbance."""
    action, obj, limit = regulator(world)
    pilot = world.closest(free, world.home(obj))
    free.remove(pilot)
    control = world.job(
        pilot,
        world.home(obj),
        world.render(action, world.phrase(obj, True), str(limit)),
    )
    world.jobs.nodes[control]["urgent"] = True
    return pilot, control


def enable_selectors(world, pilot, trigger, after):
    """Reach a selector initializer through the required inter-component link."""
    target = world.home(trigger)
    if not nx.has_path(world.routes, world.home(pilot), target):
        carrier, enter, destination = vehicle(world, target)
        board = world.job(
            pilot,
            world.home(carrier),
            world.render(enter, world.phrase(carrier)),
            {parent(pilot): carrier},
            after,
        )
        leave = world.job(
            pilot,
            carrier,
            world.render(world.transfers["exit"], world.phrase(carrier)),
            {parent(pilot): destination},
            [board],
        )
        after = [leave]
    return world.take(pilot, target, trigger, after)


def sources(world, caller):
    """Identify the visibility guard for each unresolved assignment."""
    for key, vs, yes in caller["guards"]:
        if yes and world.state[key] not in vs:
            (value,) = vs
            hidden = next(attributes(world, value, None), None)
            if hidden is None:
                raise ValueError("missing visibility writer")
            reveal = handler(world, hidden, 0)
            mobile = bool(positive(reveal.tests, world.roles["direct"]))
            yield mobile, key, value, hidden


def substitutions(world, free, caller):
    """Reserve constrained actors before choosing free couriers."""
    pickup = {}
    operators = set()
    crossings = []
    for mobile, key, value, hidden in sorted(sources(world, caller), reverse=True):
        if mobile:
            actor, held, restore = expose(world, free, value, hidden)
            crossings.append(restore)
        else:
            actor, held, operator = activate(world, free, value, hidden)
            operators.add(operator)
        pickup[key] = actor, held, value
    if len(operators) != 1:
        raise ValueError("ambiguous terminal operator")
    return pickup, operators.pop(), crossings


def deliver(world, pickup, enabled):
    """Regress each global selector through its displaced object."""
    for key, (actor, held, value) in sorted(pickup.items()):
        old = world.state[key]
        dest = world.home(old)
        swap = world.render(
            exchange(world, key, old),
            world.phrase(old, True),
            world.phrase(value, True),
        )
        world.job(actor, world.home(dest), swap, {key: value}, [held, enabled])


def compile_jobs(world, caller):
    """Regress terminal selectors and substitutions through object visibility gates."""
    verb, fields = controls(world, caller)
    trigger = initialize(world, fields)
    free = world.actors.copy()
    pilot, control = stabilize(world, free)
    pickup, operator, crossings = substitutions(world, free, caller)
    enabled = enable_selectors(world, pilot, trigger, [control, *crossings])
    deliver(world, pickup, enabled)
    return operator, verb, fields


def solve(args, exc, goal):
    """Recover and execute a cooperative candidate for independent replay."""
    try:
        world = World(args, exc)
        (caller,) = goal["callers"]
        actor, verb, fields = compile_jobs(world, caller)
        world.run()
        for key in fields:
            obj = world.state[key]
            world.commands.append(
                world.names[actor] + "," + world.render(verb, world.phrase(obj, True))
            )
        return {
            "commands": world.commands,
            "status": "candidate",
            "jobs": len(world.jobs),
        }
    except (
        StopIteration,
        KeyError,
        ValueError,
        IndexError,
        nx.NetworkXException,
    ) as error:
        return {"status": "unsupported movement actors", "reason": str(error)}

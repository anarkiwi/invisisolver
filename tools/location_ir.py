"""Infer room-bound operations and replay shortest symbolic suffixes."""

from collections import defaultdict
import json

from tools import (
    action_sites,
    containment,
    dispatch,
    finite,
    finite_plan,
    location_plan,
    location_static,
    location_load,
    location_events,
    model,
    panel,
    passes,
    producers,
    puzzle_ir,
    room_closure,
    room_map,
    victory_slice,
    world,
)

HERE = "global:0"


def positive(relation, key):
    """Return enumerated parser arguments when known."""
    _, values, include = relation.params.get(key, (key, (), False))
    return sorted(values) if include else []


def room_objects(fields, rows, directions, rooms):
    """Identify the common room-local object list from door references."""
    props = defaultdict(dict)
    for key, field in fields.items():
        if key.startswith("property:"):
            _, obj, n = key.split(":")
            if n not in directions and int(obj) in rooms:
                props[int(obj)][n] = field["initial"].to_bytes(field["width"], "big")
    return local_objects(rows, props)


def local_objects(rows, props):
    """Collect shared doors and objects referenced by the inferred property."""
    local = defaultdict(set)
    candidates = []
    for row in rows:
        if "door" in row:
            room, door = row["object"], row["door"]
            local[door].add(room)
            candidates.append({n for n, items in props[room].items() if door in items})
    common = set.intersection(*candidates) if candidates else set()
    if len(common) == 1:
        prop = common.pop()
        for room, properties in props.items():
            for obj in properties.get(prop, ()):
                local[obj].add(room)
    return local


def comparisons(fn, row):
    """Recover literal signed branches on unmodified entry globals."""
    for pc, truth in fn["guards"].get(str(row.get("pc")), ()):
        if pc not in row.get("gaps", ()):
            continue
        atom = fn["tests"][str(pc)]["value"]
        expr = fn["defs"].get(str(atom.get("ref")), {})
        if expr.get("op") not in ("signed_gt", "signed_lt"):
            continue
        left, right = expr["args"]
        if "global" in left and "word" in right:
            slot = left["global"]["slot"]
            if not any(e["op"] == {"store_global": slot} for e in fn["effects"]):
                yield (
                    f"global:{slot}",
                    {expr["op"]: right["word"], "offset": 0},
                    truth,
                )


def dispatched(arcs, index):
    """Prefer a specific object handler over generic writes for the same command."""
    specific = set()
    generic = set()
    for arc in arcs:
        row = arc.rule
        actions = positive(finite_plan.Relation(row), "action")
        if not arc.commands or "exit" in row:
            continue
        if any(r.startswith("property:") for r in index.roots.get(row["routine"], ())):
            specific.update(
                (arc.source, action, item)
                for action in actions
                for item in row["effects"].items()
            )
        else:
            generic.add(row["routine"])
    for arc in arcs:
        if arc.rule["routine"] in generic and any(
            (arc.source, action, item) in specific
            for action in positive(finite_plan.Relation(arc.rule), "action")
            for item in arc.rule["effects"].items()
        ):
            continue
        yield arc


def boundaries(rules, bit, containers=()):
    """Infer container access tests from transfers guarded by an open flag."""
    result = {}
    if bit is not None:
        for row in rules:
            candidates = set(containment.parents(row["effects"]).values())
            if containers:
                candidates.update(
                    containers.intersection(
                        positive(finite_plan.Relation(row), "direct")
                    )
                )
            for dest in candidates:
                field = f"attribute:{dest}:{bit}"
                if any(
                    k == field and yes and values == [1]
                    for k, values, yes in row.get("guards", ())
                ):
                    result[dest] = [(field, [1], True)]
    return result


def helper_rules(index, rules):
    """Reuse projected helper writes at guarded, literal V3 command calls."""
    summaries = defaultdict(list)
    for row in rules:
        if "exit" not in row and not row.get("deltas") and not row.get("actions"):
            summaries[row["routine"]].append(row)
    for root, fn in index.functions.items():
        if not index.roots[root]:
            continue
        paths = None
        for e in fn["effects"]:
            if e["op"] != "call" or len(e["args"]) != 1:
                continue
            dest = 2 * e["args"][0].get("word", 0)
            if dest == root or dest not in summaries:
                continue
            if paths is None:
                paths = dict(finite.dominators(fn))
            yield from compose_call(
                index, root, e["pc"], paths[e["pc"]][:-1], summaries[dest]
            )


def compose_call(index, root, pc, prefix, rows):
    """Discharge callee tests on fields already assigned by the caller."""
    guards, params, gaps, constants = finite.conditions(
        index.functions[root], pc, index.roles, index.fields
    )
    if not any(key == "action" and yes for key, _, yes in params):
        return
    effects = {}
    for site in prefix:
        assignment = finite.assignment(index.functions[root], site, constants)
        if not assignment or assignment[0] not in index.fields or assignment[1] is None:
            return
        effects[assignment[0]] = assignment[1]
    for row in rows:
        child = index.functions[row["routine"]]
        tests = row.get("guards", []) + list(comparisons(child, row))
        if any(
            k in effects and not finite_plan.matches(effects[k], test)
            for k, test in finite_plan.normalize(tests).items()
        ):
            continue
        yield {
            **row,
            "routine": root,
            "pc": pc,
            "helper": [row["routine"], row["pc"]],
            "guards": guards + [test for test in tests if test[0] not in effects],
            "effects": effects | row["effects"],
            "params": params + row.get("params", []),
            "gaps": gaps + row.get("gaps", []),
        }


class ActorScopeError(ValueError):
    """Movement effects do not identify a single controllable actor."""

    def __init__(self, actors, index, ir):
        super().__init__("expected one movement actor", sorted(actors))
        self.actors = sorted(actors)
        self.index = index
        self.ir = ir


def load_models(index, player, roles):
    """Recognize actor-relative and literal inventory transfers."""
    direct = next(
        (int(k.split(":")[1]) for k, v in roles.items() if v == "direct"),
        None,
    )
    actor_slot = next(
        (int(k.split(":")[1]) for k, v in roles.items() if v == "actor"), None
    )
    return (
        list(puzzle_ir.loads(index.functions, direct, player, actor_slot))
        if direct is not None
        else []
    )


class Compiler:  # pylint: disable=too-many-instance-attributes
    """Resolve room anchors through exits, dispatch properties and containment."""

    def __init__(self, ir, index, projection, state):
        self.lexicon = None
        self.room_nouns = {}
        self.number_token = projection.get("number_token")
        self.roles = projection["roles"]
        self.initial = state
        self.arrivals = location_plan.Arrivals(state)
        self.directions = ir["grammar"]["directions"]
        self.index = index
        self.forms = projection["forms"]
        self.templates = defaultdict(list)
        for form in self.forms:
            self.templates[form["action"]].extend(form["templates"])
        self.rules = projection["rules"]
        self.excluded = projection.get("excluded", {})
        self.rules.extend(
            list(
                location_static.argument_stores(index, projection["roles"], self.rules)
            )
        )
        rows = list(model.exits(index.fields, self.directions))
        self.rooms = room_map.rooms_for(rows, index.fields)
        self.tree = containment.Forest(state, self.rooms)
        self.doors = room_objects(index.fields, rows, self.directions, self.rooms)
        actors = {
            k
            for r in self.rules
            if "exit" in r
            for k in r["effects"]
            if k.startswith("parent:")
        }
        if len(actors) != 1:
            raise ActorScopeError(actors, index, ir)
        (self.actor,) = actors
        self.player = int(self.actor.split(":")[1])
        self.boundaries = boundaries(
            self.rules,
            action_sites.open_bit(ir),
            self.tree.contents.keys() - self.rooms - {self.player},
        )
        self.unplaced = set()
        callbacks = puzzle_ir.object_handlers(
            index.functions, index.roots, self.directions
        )
        take = {
            a
            for a, rows in self.templates.items()
            if any(t["template"] == "get <direct>" for t in rows)
        }
        self.loads = load_models(index, self.player, self.roles)
        self.take = take
        self.instruments = defaultdict(set)
        self.transfers = defaultdict(set)
        for door in self.doors:
            for lock, key in puzzle_ir.barriers(callbacks, door, index.roles, take):
                self.instruments[lock].add(key)
                for tool, _, _ in puzzle_ir.transfers(
                    callbacks, index.roles, key, self.player
                ):
                    self.transfers[key].add(tool)
        self.mobile = self.placements()

    def homes(self, item):
        """Follow initial containment, retaining both sides of a shared door."""
        for obj in self.tree.path(item):
            if obj == self.player:
                break
            if obj in self.rooms:
                return {obj}
            if obj in self.doors:
                return self.doors[obj]
        return set()

    def local(self, row, rule):
        """Anchor callbacks before selecting generic object operations."""
        owners = [
            int(s.split(":")[1])
            for s in self.index.roots.get(row["routine"], ())
            if s.startswith("property:")
        ]
        direct = positive(rule, "direct") or owners
        if positive(rule, "number") and HERE in rule.guards:
            _, rooms, yes = rule.guards[HERE]
            if yes:
                return sorted(self.rooms.intersection(rooms)), direct, []
        indirect = positive(rule, "indirect")
        if len(owners) == 1 and direct and owners[0] not in direct and not indirect:
            templates = [
                t["template"]
                for action in positive(rule, "action")
                for t in self.templates[action]
                if t["template"]
            ]
            if templates and all("<indirect>" in t for t in templates):
                indirect = owners
        if len(direct) == 1 and self.instruments.get(direct[0], set()).intersection(
            indirect
        ):
            return sorted(self.homes(direct[0])), direct, indirect
        for objects in (indirect, owners, direct):
            places = set().union(*(self.homes(obj) for obj in objects))
            if places:
                return sorted(places), direct, indirect
        return [], direct, indirect

    def placements(self):
        """Find alternate work sites from two-object operations on portable objects."""
        sites = defaultdict(set)
        for row in self.rules:
            rule = finite_plan.Relation(row)
            if not rule.accepts() or not positive(rule, "indirect"):
                continue
            rooms, direct, _ = self.local(row, rule)
            if (
                len(direct) == 1
                and self.initial.get(f"parent:{direct[0]}") in self.rooms
            ):
                sites[direct[0]].update(rooms)
        return {
            obj: places
            for obj, places in sites.items()
            if places - self.homes(obj)
            and any(
                r["effects"].get(f"parent:{obj}") == self.player for r in self.rules
            )
        }

    def drops(self):
        """Specialize a grammar helper moving the direct object to HERE."""
        for root, fn in self.index.functions.items():
            for e in fn["effects"]:
                if e["op"] != "move":
                    continue
                obj, dest = e["args"]
                slot = obj.get("global", {}).get("slot")
                if (
                    self.index.roles.get(f"global:{slot}") != "direct"
                    or dest.get("global", {}).get("slot") != 0
                ):
                    continue
                for form in self.forms:
                    if any(
                        t["template"] == "drop <direct>" for t in form["templates"]
                    ) and any(
                        call["op"] == "call" and call["args"][0] == {"word": root // 2}
                        for call in self.index.functions[form["routine"]]["effects"]
                    ):
                        yield from self.ground_drop(root, e["pc"], form["action"])

    def ground_drop(self, root, pc, action):
        """Carry the parent assignment between the two local interfaces."""
        for obj, rooms in self.mobile.items():
            key = f"parent:{obj}"
            for room in sorted(rooms):
                row = {
                    "routine": root,
                    "pc": pc,
                    "guards": [[key, [self.player], True]],
                    "effects": {key: room},
                    "actions": [action],
                    "gaps": [pc],
                }
                commands = self.render(finite_plan.Relation(row), room, [obj], [])
                yield location_plan.Arc(room, room, row, commands)

    def scoped(self, row, rule):
        """Constrain mobile-object callbacks to the room or carried inventory."""
        rooms, direct, indirect = self.local(row, rule)
        if len(direct) > 1:
            yield from self.alternatives(row, direct)
            return
        yield from self.ground(row, rule, (rooms, direct, indirect))

    def alternatives(self, row, direct):
        """Resolve a shared handler to a single direct object per command."""
        for item in direct:
            variant = dict(
                row, params=row.get("params", []) + [["direct", [item], True]]
            )
            bound = finite_plan.Relation(variant)
            if bound.accepts():
                yield from self.scoped(variant, bound)

    def ground(self, row, rule, binding):
        """Apply possession and source constraints to a resolved binding."""
        rooms, direct, indirect = binding
        obj = direct[0] if direct else None
        guards = []
        for field, value in row["effects"].items():
            if not field.startswith("parent:") or value != self.player:
                continue
            item = int(field.split(":")[1])
            if item in self.transfers:
                if obj not in self.transfers[item]:
                    return
                rooms = sorted(self.homes(item))
                guards.append([f"access:{obj}", [self.player], True])
                indirect = [i for i in indirect if i != item] or indirect
            if field in rule.guards and obj == item:
                _, containers, included = rule.guards[field]
                if included:
                    rooms = sorted(set().union(*(self.homes(o) for o in containers)))
            elif self.initial[field] in self.rooms and (
                (obj == item and not indirect) or item in self.transfers
            ):
                guards.append([field, [self.initial[field]], True])
        if (
            obj
            and len(indirect) == 1
            and row["effects"].get(f"parent:{obj}") in (indirect[0], self.player)
        ):
            guards.append([f"access:{obj}", [self.player], True])
        if len(indirect) == 1 and indirect[0] in self.instruments.get(obj, ()):
            guards.append([f"access:{indirect[0]}", [self.player], True])
        if (
            obj in self.mobile
            and not indirect
            and not rule.guards.get(f"parent:{obj}", (None, None, False))[2]
        ):
            rooms = sorted(set(rooms) | self.mobile[obj])
        if not rooms:
            self.unplaced.add(row["routine"])
        yield from self.at_sites(row, rule, (rooms, direct, indirect), guards)

    def at_sites(self, row, rule, binding, guards):
        """Resolve HERE only after selecting the receiver."""
        rooms, direct, indirect = binding
        obj = direct[0] if direct else None
        for room in rooms:
            source = (
                location_static.bind_prefix(self.index, row, room, direct, indirect)
                if "prefix" in row
                else row
            )
            if source:
                commands = self.render(rule, room, direct, indirect, row["routine"])
                if arc := self.bind(source, room, commands):
                    arc.rule["guards"].extend(guards)
                    for item in source.get("present", ()):
                        arc.rule["guards"].append([f"parent:{item}", [room], True])
                    arc.rule["guards"].extend(self.scope_tests(obj, source, room))
                    yield arc

    def scope_tests(self, obj, row, room):
        """Require access through the container for a nested pickup."""
        if not obj:
            return
        key = f"parent:{obj}"
        take = row["effects"].get(key) == self.player and self.take.intersection(
            row.get("actions", ())
        )
        if "prefix" in row and row["effects"].get(key) == room:
            yield [f"access:{obj}", [self.player], True]
        if take:
            yield [key, [self.player], False]
        if take and self.tree.parent.get(obj) not in self.rooms:
            yield [f"access:{obj}", [room], True]
        if obj in self.mobile and not any(
            g[0] == key and g[2] for g in row.get("guards", ())
        ):
            yield [key, [room] if take else [room, self.player], True]

    def noun(self, rule, room, obj, root):
        """Bind a numeric token or a paired room-local vocabulary entry."""
        numbers = positive(rule, "number")
        if len(numbers) == 1 and self.number_token in self.lexicon[1].get(obj, ()):
            return str(numbers[0])
        nouns = self.room_nouns.get((root, room), ())
        if obj == room and len(nouns) == 1:
            return next(iter(nouns))
        return producers.object_phrase(self.lexicon, obj, self.player, room)

    def render(self, rule, room, direct, indirect, root=None):
        """Bind a literal noun phrase only for a resolved object argument."""
        choices = []
        for action in positive(rule, "action"):
            for row in self.templates[action]:
                cmd = row["template"]
                if not cmd or ("<indirect>" in cmd) != bool(indirect):
                    continue
                for slot, objects in (("<direct>", direct), ("<indirect>", indirect)):
                    if slot in cmd and len(objects) == 1:
                        noun = self.noun(rule, room, objects[0], root)
                        if noun:
                            cmd = cmd.replace(slot, noun)
                if "<" not in cmd:
                    choices.append(cmd)
        return (min(choices, key=lambda c: (len(c), c)),) if choices else ()

    def bind(self, row, source, commands):
        """Specialize HERE while retaining the actor's physical parent."""
        target = row["effects"].get(HERE, source)
        if target not in self.rooms:
            return None
        fn = self.index.functions.get(row["routine"])
        guards = []
        for test in comparisons(fn, row) if fn else ():
            if test[0] in self.roles:
                values = positive(finite_plan.Relation(row), self.roles[test[0]])
                if values and not finite_plan.intersect(
                    set(values), finite_plan.normalize([test])[test[0]]
                ):
                    return None
            else:
                guards.append(test)
        for test in row.get("guards", ()):
            if test[0] != HERE:
                guards.append(test)
            elif not finite_plan.matches(source, finite_plan.normalize([test])[HERE]):
                return None
        return location_plan.Arc(source, target, dict(row, guards=guards), commands)

    def leave(self, arcs):
        """Bind a grammar handler calling the actor-to-HERE helper."""
        move = [{"word": self.player}]
        helpers = set()
        for root, fn in self.index.functions.items():
            for e in fn["effects"]:
                if (
                    e["op"] == "move"
                    and e["args"][:1] == move
                    and e["args"][1].get("global", {}).get("slot") == 0
                    and not fn["guards"].get(str(e["pc"]))
                ):
                    helpers.add(root)
        seats = {
            (a.source, a.rule["effects"][self.actor])
            for a in arcs
            if a.source == a.target and self.actor in a.rule["effects"]
        }
        for form in self.forms:
            fn = self.index.functions.get(form["routine"])
            if not fn or form["arity"] != 1:
                continue
            for e in fn["effects"]:
                if e["op"] != "call" or 2 * e["args"][0].get("word", 0) not in helpers:
                    continue
                for room, obj in sorted(seats):
                    row = {
                        "routine": form["routine"],
                        "pc": e["pc"],
                        "guards": [[self.actor, [obj], True]],
                        "effects": {self.actor: room},
                        "actions": [form["action"]],
                        "gaps": [e["pc"]],
                    }
                    commands = self.render(finite_plan.Relation(row), room, [obj], [])
                    if commands:
                        yield location_plan.Arc(room, room, row, commands)

    def arcs(self, lexicon):
        """Discard unbound handlers rather than making them globally executable."""
        self.lexicon = lexicon
        for row in self.rules:
            rule = finite_plan.Relation(row)
            if not rule.accepts():
                continue
            if "exit" in row:
                _, src, code = row["exit"].split(":")
                cmd = min(self.directions[code], key=lambda c: (len(c), c))
                arc = self.bind(row, int(src), (cmd,))
                if arc:
                    yield arc
                continue
            if not positive(rule, "action"):
                continue
            yield from self.scoped(row, rule)
        yield from self.drops()


def timed(args, index, boot, state):
    """Materialize verified opening transitions only from the actual boot prompt."""
    if not args.wait_limit:
        return
    _, ir = victory_slice.lift(args, paths=True)
    compiler = passes.Compiler(index, ir, state)
    rules, _, _ = compiler.compile(args.output)
    for plan in passes.probe(args, compiler, ir, rules, boot):
        if plan["verified"]:
            commands = plan["commands"][:-1]
            turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
            changes = {k: v for t in turns for k, _, v in model.deltas(t)}
            yield location_plan.Arc(
                0,
                state[HERE],
                {"effects": changes, "event": plan["door"]},
                tuple(commands),
                len(commands),
            )


def lift_handlers(args):
    """Index handlers, including paired callbacks, independently of the player model."""
    data = args.story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(
        args.solver, args.story, data, fields, ["--handlers"], paired=True
    )
    return data, ir, victory_slice.Slice(ir, roots, fields)


def compile_story(args):
    """Lift the playable operations independently of any particular goal."""
    data, ir, index = lift_handlers(args)
    fields = index.fields
    (boot,) = panel.trace_report(
        args.solver, args.story, args.seed, [], ["--prompt-bytes"]
    )["turns"]
    state = {k: v["initial"] for k, v in fields.items()}
    state.update((k, v) for k, _, v in model.deltas(boot))
    projection = finite.compile_ir(args.story, args.solver, data, fields, ir)
    projection["excluded"] = {}
    projection["rules"] = list(
        location_static.specialize(
            index, state, projection["rules"], projection["excluded"]
        )
    )
    if not getattr(args, "without_helpers", False):
        projection["rules"] += list(helper_rules(index, projection["rules"]))
        projection["rules"] += list(location_static.grammar_calls(index, projection))
    compiler = Compiler(ir, index, projection, state)
    compiler.room_nouns = location_static.room_nouns(ir, fields, data)
    lexicon = producers.object_vocabulary(data, tuple(ir["objects"].items()))
    arcs = list(dispatched(list(compiler.arcs(lexicon)), index))
    arcs.extend(list(compiler.leave(arcs)))
    arcs.append(location_plan.Arc(0, state[HERE], {}, cost=0))
    return compiler, arcs, boot, ir


def build(args):
    """Start from boot and a labelled terminal site without a guide."""
    compiler, arcs, boot, ir = compile_story(args)
    index = compiler.index
    terminal, _ = room_closure.terminal(index, ir, args.output)
    if not terminal["equivalent"]:
        raise ValueError("unsupported terminal")
    (target,) = {
        int(s.split(":")[1]) for s in terminal["roots"] if s.startswith("property:")
    }
    tests = [
        (g["field"], g.get("in", g.get("not_in")), "in" in g)
        for g in terminal["guards"]
        if g["field"] in index.fields
    ]
    arcs.extend(timed(args, index, boot, compiler.initial))
    return compiler, arcs, target, tests


def frontier(table, compiler):
    """Identify unsatisfied exit tests and lifted writers missing from routing."""
    rows = []
    for arc in table.arcs:
        guards = arc.rule.get("guards", []) + [("@room", [arc.source], True)]
        effects = arc.rule.get("effects", {}) | {"@room": arc.target}
        rows.append(dict(arc.rule, guards=guards, effects=effects))
    values, _ = finite_plan.closure(table.initial | {"@room": 0}, rows)
    reached = values["@room"]
    blocked = []
    for arc, rule in zip(table.arcs, table.rules):
        if arc.source not in reached or arc.target in reached:
            continue
        missing = {}
        for key, test in rule.guards.items():
            if not finite_plan.intersect(values[key], test):
                missing[key] = sorted(
                    {
                        r["routine"]
                        for r in compiler.rules
                        if key in r["effects"] or key in r.get("deltas", {})
                    }
                )
        blocked.append({"from": arc.source, "to": arc.target, "missing": missing})
    return {"reachable": sorted(reached - {0}), "blocked": blocked}


def interfaces(table, path, tests):
    """Retain the preimage on both sides of every chosen operation."""
    # Replay can drop items outside the symbolic assignment domains.
    domains = {
        k: vs | {-1} if k.startswith("parent:") else vs
        for k, vs in table.domains.items()
    }
    needs = finite_plan.Relation({"guards": tests}).preimage((), domains)
    result = [dict(needs)]
    for i in reversed(path):
        needs = table.rules[i].preimage(needs, domains)
        result.append(dict(needs))
    return result[::-1]


def prepare(compiler, arc, state, needs):
    """Reserve capacity before a generic acquisition."""
    if not compiler.take.intersection(arc.rule.get("actions", ())):
        return []
    for field, value in arc.rule["effects"].items():
        if field.startswith("parent:") and value == compiler.player:
            return location_load.unload(
                compiler, state, int(field.split(":")[1]), arc.source, needs
            )
    return []


def observed(args, commands, count):
    """Return the last writes during one operation, including capacity drops."""
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    return {k: v for turn in turns[-count:] for k, _, v in model.deltas(turn)}


def check(args, steps, compiler, demands):
    """Validate all suffix requirements against the native prompt history."""
    state = compiler.initial.copy()
    commands = []
    changes = {}
    report = {"commands": commands, "unloaded": []}
    for i, arc in enumerate(steps):
        if not arc.cost:
            continue
        if not arc.commands:
            return dict(report, status="unbound", step=i)
        drops = prepare(compiler, arc, state, demands[i])
        if drops is None:
            return dict(report, status="capacity", step=i)
        commands.extend(cmd for _, cmd in drops)
        report["unloaded"].extend(obj for obj, _ in drops)
        commands.extend(arc.commands)
        changes.update(observed(args, commands, arc.cost + len(drops)))
        state.update(changes)
        physical = containment.Forest(state, compiler.rooms).location(compiler.player)
        if physical and physical != arc.target:
            return dict(report, status="wrong actor location", actual=physical, step=i)
        if state[HERE] != arc.target:
            return dict(report, status="wrong room", actual=state[HERE], step=i)
        missed = [k for k, vs in demands[i + 1].items() if state[k] not in vs]
        if missed:
            return dict(report, status="guard mismatch", fields=missed, step=i)
        compiler.arrivals.remember(arc.target, commands, changes)
    return dict(report, status="predicates reached")


def probe(args, compiler, table, trigger, log):
    """Regress through the registering handler before observing its timer."""
    arc, callback, _ = trigger
    tests = arc.rule["guards"] + [(compiler.actor, [arc.source], True)]
    plan = solve(args, compiler, table, arc.source, tests)
    replay = plan.get("replay", {})
    status = replay.get("status", plan["status"])
    commands = replay.get("commands", [])
    events = []
    if status == "predicates reached":
        events = list(
            location_events.triggered(args, table, trigger, compiler.actor, commands)
        )
        status = "observed" if events else "no crossing"
    log.append(
        {
            "room": arc.source,
            "trigger": arc.commands,
            "callback": callback,
            "status": status,
            "expanded": plan["expanded"],
            "reused": plan.get("reused", 0),
            "last": commands[-3:],
            "missed": replay.get("fields", []),
        }
    )
    return events


def pickup_rooms(table, trigger, player):
    """Locate acquisitions feeding local authorization guards."""
    arc, _, _ = trigger
    for field, values, positive_test in arc.rule["guards"]:
        if (table.initial[field] in values) == positive_test:
            continue
        for i in table.writers[arc.source, field]:
            for key, _, _ in table.rules[i].guards.values():
                if not key.startswith("parent:") or key == f"parent:{player}":
                    continue
                for step in table.arcs:
                    if (
                        step.source != arc.source
                        and step.rule.get("effects", {}).get(key) == player
                    ):
                        yield step.source


def relevant(table, trigger, blocked=None):
    """Only queue timers whose effects can contribute to a local exit."""
    arc, _, writes = trigger
    if blocked is not None and not any(
        writes.intersection(b["missing"]) for b in blocked
    ):
        return False
    return any(test[0] in writes for test in location_events.demands(table, arc.source))


def discover(args, compiler, arcs):
    """Retry unreachable trigger guards as new transitions become available."""
    scheduled = list(location_events.triggers(compiler)) if args.wait_limit else []
    seen = set()
    completed = set()
    log = []
    while True:
        table = location_plan.Table(
            arcs, compiler.initial, compiler.rooms, compiler.boundaries
        )
        coverage = frontier(table, compiler)
        coverage["probes"] = log
        rooms = {b["from"] for b in coverage["blocked"]} - seen
        if not args.wait_limit:
            return table, coverage
        extra = [
            event
            for room in sorted(rooms)
            for event in location_events.events(args, table, room, compiler.actor)
        ]
        sites = {
            room
            for trigger in scheduled
            if trigger[0].source in coverage["reachable"]
            and trigger[0].source not in seen
            for room in pickup_rooms(table, trigger, compiler.player)
            if room in coverage["reachable"]
        }
        for room in sorted(sites):
            solve(args, compiler, table, room, [])
        for n, trigger in enumerate(scheduled):
            if n in completed or trigger[0].source not in coverage["reachable"]:
                continue
            if not relevant(
                table,
                trigger,
                coverage["blocked"] if trigger[0].source in seen else None,
            ):
                continue
            extra.extend(probe(args, compiler, table, trigger, log))
            if log[-1]["status"] not in ("exhausted", "outside domains"):
                completed.add(n)
        seen.update(coverage["reachable"])
        if not extra:
            return table, coverage
        arcs = arcs + extra


def main(argv=None):
    """Emit a private planning report."""
    parser = victory_slice.arguments(__doc__)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--wait-limit", type=int, default=16)
    parser.add_argument("--limit", type=int, default=10000)
    parser.add_argument("--room", type=int)
    parser.add_argument("--goal", type=json.loads, default={})
    args = parser.parse_args(argv)
    compiler, arcs, target, tests = build(args)
    if args.room:
        target = args.room
        tests = [(k, [v], True) for k, v in args.goal.items()]
    table, coverage = discover(args, compiler, arcs)
    report = (
        solve(args, compiler, table, target, tests)
        if target in coverage["reachable"]
        else {
            "status": "outside relaxed frontier",
            "expanded": 0,
            "target": target,
            "tests": tests,
        }
    )
    report["frontier"] = coverage
    print(json.dumps(report))


def solve(args, compiler, table, target, tests):
    """Recover and replay a witness from the populated room table."""
    arcs = table.arcs
    report = table.solve(0, target, tests, args.limit, compiler.arrivals)
    steps = [arcs[i] for i in report.get("path", [])]
    if "path" in report:
        demands = interfaces(table, report["path"], report["bindings"])
        if prefix := report.pop("prefix"):
            steps.insert(0, prefix)
            demands.insert(0, {})
            report["reused"] = prefix.cost
        report["carry_before"] = [
            sorted(
                int(k.split(":")[1])
                for k, vs in need.items()
                if k.startswith("parent:") and vs == {compiler.player}
            )
            for need in demands[:-1]
        ]
        report["replay"] = check(args, steps, compiler, demands)
    report.update(
        target=target,
        tests=tests,
        arcs=len(arcs),
        unplaced=sorted(compiler.unplaced),
        steps=[vars(step) for step in steps],
    )
    return report


if __name__ == "__main__":
    main()

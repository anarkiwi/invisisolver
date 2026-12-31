"""Regress collection membership through V3 parser roles and effect paths."""

from collections import defaultdict
from itertools import product

from .effects import (
    ROOM,
    Action,
    Literal,
    hooks,
    templates,
    reaches,
    intruders,
    permits,
    relocations,
)
from .routes import routes
from .scope import Scope
from .burden import recover_limit


def _noun(obj, words):
    parts = obj["name"].lower().split()
    for prop in obj["properties"]:
        data = bytes(prop["data"])
        if len(data) % 2:
            continue
        group = [
            words.get(int.from_bytes(data[i : i + 2], "big"))
            for i in range(0, len(data), 2)
        ]
        if group and all(group):
            yield from sorted(
                group, key=lambda w: not any(part.startswith(w) for part in parts)
            )


def _command(form, nouns):
    if len(form["slots"]) != len(nouns) or not all(nouns) or not form["verbs"]:
        return None
    tokens = [min(form["verbs"], key=len)]
    for slot, noun in zip(form["slots"], nouns):
        if slot["preposition"] is not None:
            if not slot["aliases"]:
                return None
            tokens.append(min((w["text"] for w in slot["aliases"]), key=len))
        tokens.append(noun)
    return " ".join(tokens)


def _flag(item, bit):
    return ("flag", item, bit)


def _parent(item):
    return ("parent", item)


def _match(arg, value, roles):
    if isinstance(arg, dict):
        return arg["fixed"] == value
    return roles.setdefault(arg, value) == value


def _resolve(arg, roles):
    return arg["fixed"] if isinstance(arg, dict) else roles[arg]


def _effect(change, roles):
    kind, item, *args = change
    if kind == "global":
        return (kind, item), args[0]
    item = _resolve(item, roles)
    if kind == "parent":
        return _parent(item), _resolve(args[0], roles)
    return (kind, item, args[0]), int(args[1])


def _bind(change, key, value, roles):
    kind, item, *args = change
    if kind == "global":
        return item == key[1] and args[0] == value
    if not _match(item, key[1], roles):
        return False
    if kind == "parent":
        return _match(args[0], value, roles)
    return args == [key[2], value]


def _conditions(tests, roles):
    literals = []
    for test in tests:
        kind, (left, right, positive) = next(iter(test.items()))
        if kind == "global":
            if len(right) != 1 and positive:
                return None
            literals.extend(Literal(("global", left + 16), v, positive) for v in right)
            continue
        subject = _resolve(left, roles)
        if kind == "flag":
            literals.append(Literal(_flag(subject, right), int(positive)))
        elif kind == "parent":
            literals.append(Literal(_parent(subject), _resolve(right, roles), positive))
        elif (
            kind != "equal"
            or (subject in [_resolve(a, roles) for a in right]) != positive
        ):
            return None
    return literals


def _split(variants, guards, writes):
    """Disjoint cases for the first failing guard and for success."""
    for before, changes in variants:
        prefix = list(before)
        for guard in guards:
            yield (*prefix, guard._replace(positive=not guard.positive)), changes
            prefix.append(guard)
        yield tuple(prefix), (*changes, *writes)


class Projection:  # pylint: disable=too-many-instance-attributes
    """Create grounded producers on demand from a prompt snapshot."""

    def __init__(self, ir, links, memory):
        if (
            links["story_sha256"] != ir["story"]["sha256"]
            or links["target"] is not None
        ):
            raise ValueError("expected unfiltered interactions for this IR")
        base = ir["initial_memory"]["globals"]
        self.initial = {
            ("global", var): int.from_bytes(memory[pos : pos + 2], "big")
            for var, pos in enumerate(range(base, min(len(memory), base + 480), 2), 16)
        }
        (actor,) = (
            int(k) for k, v in ir["dependencies"]["bindings"].items() if v == ["actor"]
        )
        self.actor = self.initial["global", actor]
        self.initial[ROOM] = self.initial["global", 16]
        self.scope = Scope(ir)
        self.initial["limit",] = recover_limit(ir, memory, self.actor)
        self._objects(ir, memory)
        self._map(ir)
        self._index(ir, links)

    def _objects(self, ir, memory):
        words = {e["address"]: e["text"] for e in ir["dictionary"]}
        self.nouns = {}
        for obj in ir["objects"]:
            item, offset = obj["id"], obj["offset"]
            self.nouns[item] = list(_noun(obj, words))
            self.initial[_parent(item)] = memory[offset + 4]
            for bit in range(32):
                self.initial[_flag(item, bit)] = (
                    memory[offset + bit // 8] >> (7 - bit % 8)
                ) & 1
        self.locations = {}

    def _map(self, ir):
        self.intruders = defaultdict(dict)
        for room, actor_id in intruders(ir):
            self.intruders[room][actor_id] = room
        self.rooms = set()
        self.local = defaultdict(set)
        self.moves = defaultdict(list)
        self._routes(ir)
        self.locations = {i: self.location(i) for i in self.nouns}

    def _index(self, ir, links):
        self.bindings = {
            int(k): v[0]
            for k, v in ir["dependencies"]["bindings"].items()
            if len(v) == 1
        }
        self.bindings[16] = "room"
        self.handlers = {
            b["id"]: {i["pc"]: i for i in b["instructions"]} for b in ir["routines"]
        }
        self.owners = {pc: ops for ops in self.handlers.values() for pc in ops}
        self.receivers = {
            o["id"]: f["candidate_routine"]
            for o in ir["objects"]
            for f in o.get("fields", ())
            if f.get("candidate_routine")
        }
        self.catalog = defaultdict(list)
        for pattern, form, changes in templates(ir, links):
            for c in changes:
                if c[0] == "global" or c == changes[0]:
                    self.catalog[(c[0], c[2] if c[0] == "flag" else None)].append(
                        (c, pattern, form, changes)
                    )

    def _routes(self, ir):
        for source, target, word, pc in relocations(ir):
            self.moves[target].append(
                Action(
                    word,
                    pc,
                    (Literal(ROOM, source),),
                    (ROOM, target),
                    omissions=("call",),
                )
            )
        self._directions(ir)

    def _directions(self, ir):
        events = defaultdict(lambda: defaultdict(list))
        for room, when, effect in hooks(ir):
            events[room][when].append(effect)
        for edge in routes(ir):
            self.rooms.update((edge.source, edge.target))
            for key, _, _ in edge.guards:
                if key[0] == "flag":
                    self.local[key[1]].add(edge.source)
            variants = [(tuple(Literal(*g) for g in edge.guards), edge.effects)]
            for guards, writes in events[edge.target].items():
                variants = list(_split(variants, guards, writes))
            for extra, changes in variants:
                guards = [Literal(ROOM, edge.source), *extra]
                bit = self.scope.light
                if bit is not None and not self.initial[_flag(edge.target, bit)]:
                    guards.append(Literal(("light", self.actor, bit), 1))
                self.moves[edge.target].append(
                    Action(
                        edge.word,
                        edge.pc,
                        tuple(guards),
                        (ROOM, edge.target),
                        changes,
                        ("routine",) if edge.partial else (),
                    )
                )

    def location(self, item):
        """Return the outer room of the initial container chain."""
        if item in self.locations:
            return self.locations[item]
        seen = set()
        while item and item not in seen:
            if item in self.rooms:
                return item
            seen.add(item)
            item = self.initial.get(_parent(item))
        return None

    def _name(self, item, room):
        local = [
            w
            for j, words in self.nouns.items()
            if j != item and self.location(j) == room
            for w in words
        ]
        words = self.nouns.get(item, [])
        return next((w for w in words if w not in local), next(iter(words), None))

    def _access(self, item, room):
        guards = []
        if self.scope.hidden is not None:
            guards.append(Literal(_flag(item, self.scope.hidden), 0))
        if self.location(item) == room:
            while item != room:
                parent = self.initial[_parent(item)]
                guards.append(Literal(_parent(item), parent))
                item = parent
                if item != room and self.scope.open is not None:
                    guards.append(Literal(_flag(item, self.scope.open), 1))
        elif room not in self.local[item]:
            guards.append(Literal(_parent(item), self.actor))
        return guards

    def _bindings(self, form, tests, roles):
        for t in tests:
            match t:
                case {"equal": [str() as role, [{"fixed": value}], True]}:
                    if not _match(role, value, roles):
                        return
        if (
            len(form["slots"]) < 2
            and roles.get("indirect")
            or not form["slots"]
            and roles.get("direct")
        ):
            return
        choices = []
        for role, slot in zip(("direct", "indirect"), form["slots"]):
            if role in roles:
                choices.append([roles[role]])
            elif slot.get("find") is not None and any(
                t.get("flag") == [role, slot["find"], True] for t in tests
            ):
                choices.append(
                    [j for j in self.nouns if self.initial[_flag(j, slot["find"])]]
                )
            else:
                return
        for values in product(*choices):
            bound = {"direct": 0, "indirect": 0, **roles}
            bound.update(zip(("direct", "indirect"), values))
            if not values or all(values) and len(set(values)) == len(values):
                yield bound, values

    def _ground(self, entry, key, value, context):
        c, p, form, _ = entry
        roles = {"actor": self.actor, "action": form["action"]}
        if not _bind(c, key, value, roles):
            return
        if (
            key[0] == "flag"
            and not p["conditions"]
            and isinstance(c[1], dict)
            and len(form["slots"]) == 1
        ):
            roles["direct"] = key[1]
        if key[0] == "parent":
            if c[-1] == "actor" and len(form["slots"]) != 1:
                return
            if c[-1] == "indirect" and (
                len(form["slots"]) != 2
                or "HAVE" not in form["slots"][0]["search_flags"]
            ):
                return
        for bound, values in self._bindings(form, p["conditions"], roles):
            places = {self.location(j) for j in values} - {None}
            if "room" in bound:
                places = {bound["room"]}
            elif context and any(context in self.local[j] for j in values):
                places = {context}
            elif not places:
                places = {context}
            for room in places & self.rooms:
                bound["room"] = room
                action = self._action(entry, bound, values, (key, value))
                if action:
                    yield action

    def _permitted(self, p, bound, values, receiver):
        room = bound["room"]
        if not reaches(receiver, p["pc"], bound, self.bindings):
            return False
        if self.intruders.get(room):
            registers = {
                var: bound[role] for var, role in self.bindings.items() if role in bound
            }
            observed = {
                (j, bit): self.initial[_flag(j, bit)]
                for j in values
                for bit in range(32)
            }
            if not permits(
                self.owners.get(p["pc"]),
                p["pc"],
                registers,
                self.intruders[room],
                observed,
            ):
                return False
        return True

    def _action(self, entry, bound, values, effect):
        _, p, form, changes = entry
        room = bound["room"]
        receiver = self.handlers.get(self.receivers.get(bound["direct"]), {})
        if not self._permitted(p, bound, values, receiver):
            return None
        guards = _conditions(p["conditions"], bound)
        if guards is None:
            return None
        text = _command(form, [self._name(j, room) for j in values])
        if not text:
            return None
        for item, slot in zip(values, form["slots"]):
            if "HAVE" in slot.get("search_flags", ()):
                guards.append(Literal(_parent(item), self.actor))
            else:
                guards.extend(self._access(item, room))
        effects = dict(_effect(change, bound) for change in changes)
        effects.pop(effect[0], None)
        return Action(
            text,
            p["pc"],
            tuple(dict.fromkeys([Literal(ROOM, room), *guards])),
            effect,
            tuple(effects.items()),
            (
                ("receiver",)
                if p["pc"] in receiver
                or receiver
                and any(
                    t.get("equal") == ["direct", [{"fixed": bound["direct"]}], True]
                    for t in p["conditions"]
                )
                else ("dispatch",)
            ),
        )

    def release(self, item, room):
        """A unary parent writer from the inventory into the actor's room."""
        entries = [
            entry
            for entry in self.catalog["parent", None]
            if entry[0] == ("parent", "direct", "room")
            and len(entry[2]["slots"]) == 1
            and "HAVE" in entry[2]["slots"][0]["search_flags"]
        ]
        return next(
            (
                a
                for entry in entries
                for a in self._ground(entry, _parent(item), room, room)
                if all(
                    (self.initial.get(k, 0) == v) == pos
                    for k, v, pos in a.requires
                    if k not in (ROOM, _parent(item))
                )
            ),
            None,
        )

    def _writers(self, key, value, context):
        if key == ROOM:
            yield from self.moves[value]
        else:
            for entry in self.catalog[key[0], key[2] if key[0] == "flag" else None]:
                yield from self._ground(entry, key, value, context)

    def dependencies(self, action):
        """Enumerate facts whose producers could enable this action."""
        for key, value, positive in action.requires:
            if key[0] == "light":
                for item in self.nouns:
                    if self.initial[_flag(item, key[2])] or any(
                        self.initial[_flag(item, slot["find"])]
                        for _, _, form, _ in self.catalog["flag", key[2]]
                        for slot in form["slots"][:1]
                        if slot.get("find") is not None
                    ):
                        yield _parent(item), self.actor, None
                        yield _flag(item, key[2]), 1, self.location(item)
            elif key[0] == "global" and not positive:
                for c, *_ in self.catalog["global", None]:
                    if c[1] == key[1] and c[2] != value:
                        yield key, c[2], action.source
            elif positive and key[0] != "count_lt":
                yield key, value, (
                    action.source if key[0] in ("flag", "global") else None
                )

    def regress(self, goal):
        """Close the dependency graph over every alternative collection member."""
        targets = [
            (_parent(j), goal.holder)
            for j in self.nouns
            if self.initial[_flag(j, goal.bit)]
            and self.initial[_parent(j)] != goal.holder
        ]
        pending = [(*t, None) for t in targets]
        seen, actions = set(), {}
        while pending:
            key, value, _ = task = pending.pop()
            if task in seen or (key != ROOM and self.initial.get(key) == value):
                continue
            seen.add(task)
            for a in self._writers(*task):
                identity = (frozenset(a.requires), frozenset(a.writes), a.pc)
                if identity in actions and len(actions[identity].text) <= len(a.text):
                    continue
                pending.extend(self.dependencies(a))
                actions[identity] = a
        preferred = {a.effect for a in actions.values() if "receiver" in a.omissions}
        return targets, [
            a
            for a in actions.values()
            if not ("dispatch" in a.omissions and a.effect in preferred)
        ]

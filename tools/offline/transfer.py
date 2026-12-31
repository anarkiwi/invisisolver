"""Regress a single transfer through IR command effects, containment and exits."""

from collections import defaultdict
from dataclasses import dataclass

import z3
from tqdm import tqdm

ROOM = ("room",)


@dataclass(frozen=True)
class Action:
    """A grounded command, its supporting literals and one projected write."""

    text: str
    pc: int
    requires: tuple
    effect: tuple

    def dependencies(self):
        """A gate on a movement edge can be operated at that edge's source."""
        source = self.requires[0][1]
        for fact, value, positive in self.requires:
            if positive:
                yield fact, value, source if fact[0] == "flag" else None


def _noun(obj, words):
    name = obj["name"].lower().split()
    for prop in obj["properties"]:
        data = bytes(prop["data"])
        if len(data) % 2:
            continue
        group = [
            words.get(int.from_bytes(data[i : i + 2], "big"))
            for i in range(0, len(data), 2)
        ]
        if group and all(group):
            return next(
                (w for w in group if any(n.startswith(w) for n in name)), group[0]
            )
    return None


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


class Projection:  # pylint: disable=too-many-instance-attributes
    """Build only writers requested by the backward closure."""

    def __init__(self, ir, links, memory):
        if (
            links["story_sha256"] != ir["story"]["sha256"]
            or links["target"] is not None
        ):
            raise ValueError("expected unfiltered interactions for this IR")
        self.memory = memory
        self.base = ir["initial_memory"]["globals"]
        (actor,) = (
            int(k) for k, v in ir["dependencies"]["bindings"].items() if v == ["actor"]
        )
        self.actor = self.read(actor)
        self.initial = {ROOM: self.read(16)}
        words = {e["address"]: e["text"] for e in ir["dictionary"]}
        self.nouns = {}
        for obj in ir["objects"]:
            item, offset = obj["id"], obj["offset"]
            self.nouns[item] = _noun(obj, words)
            self.initial[_parent(item)] = memory[offset + 4]
            for bit in range(32):
                self.initial[_flag(item, bit)] = (
                    memory[offset + bit // 8] >> (7 - bit % 8)
                ) & 1
        self.directions = {
            d["number"]: min(d["words"], key=len)
            for d in ir["exits"]["directions"]
            if d["words"]
        }
        self.incoming = defaultdict(list)
        self.rooms = set()
        for edge in ir["exits"]["exits"]:
            self.rooms.add(edge["object"])
            if (
                edge["kind"] in ("to", "attribute")
                and edge["direction"] in self.directions
            ):
                self.incoming[edge["to"]].append(edge)
                self.rooms.add(edge["to"])
        self.patterns = defaultdict(list)
        for pattern in links["patterns"]:
            change = pattern["change"]
            kind, args = next(iter(change.items()))
            if not isinstance(args[1], dict) and (
                args[0] == "direct" or isinstance(args[0], dict)
            ):
                self.patterns[(kind, *args[1:])].append(
                    (pattern, links["forms"][str(pattern["syntax"])])
                )

    def read(self, variable):
        """Read a V3 global by its raw variable number."""
        start = self.base + 2 * (variable - 16)
        return int.from_bytes(self.memory[start : start + 2], "big")

    def location(self, item):
        """Look through nested initial containers."""
        seen = set()
        while item and item not in seen:
            if item in self.rooms:
                return item
            seen.add(item)
            item = self.initial.get(_parent(item))
        return None

    def _guards(self, pattern, roles):
        def resolve(arg):
            return arg["fixed"] if isinstance(arg, dict) else roles[arg]

        literals = []
        for test in pattern["conditions"]:
            kind, (left, right, positive) = next(iter(test.items()))
            if kind == "flag":
                literals.append((_flag(resolve(left), right), int(positive), True))
            elif kind == "parent":
                literals.append((_parent(resolve(left)), resolve(right), positive))
            elif kind == "global":
                if (self.read(16 + left) in right) != positive:
                    return None
            elif kind != "equal" or (resolve(left) in map(resolve, right)) != positive:
                return None
        return literals

    def _writers(self, key, value, room):
        item = key[1]
        indirect = 0
        if key[0] == "flag":
            index = ("flag", key[2], bool(value))
        elif value == self.actor:
            index = ("parent", "actor")
            room = self.location(item)
        else:
            index = ("parent", "indirect")
            indirect = value
            room = self.location(value)
        if not room:
            return
        nouns = [self.nouns.get(item)]
        if indirect:
            nouns.append(self.nouns.get(indirect))
        for pattern, form in self.patterns[index]:
            subject = pattern["change"][key[0]][0]
            if subject not in ("direct", {"fixed": item}):
                continue
            text = _command(form, nouns)
            if not text:
                continue
            guards = self._guards(
                pattern,
                {
                    "direct": item,
                    "indirect": indirect,
                    "actor": self.actor,
                    "room": room,
                    "action": form["action"],
                },
            )
            if guards is None:
                continue
            if indirect:
                if "HAVE" not in form["slots"][0]["search_flags"]:
                    continue
                guards.append((_parent(item), self.actor, True))
            if value == self.actor and key[0] == "parent":
                guards.append((key, self.initial[key], True))
            yield Action(
                text, pattern["pc"], ((ROOM, room, True), *guards), (key, value)
            )

    def _moves(self, room):
        for edge in self.incoming[room]:
            guards = [(ROOM, edge["object"], True)]
            gate = edge["attribute"]
            if gate:
                guards.append(
                    (_flag(gate["object"], gate["number"]), int(gate["set"]), True)
                )
            yield Action(
                self.directions[edge["direction"]],
                edge["reader"],
                tuple(guards),
                (ROOM, room),
            )

    def regress(self, goal):
        """Follow alternative producers until all dependencies close or repeat."""
        targets = [
            (_parent(item), goal.holder)
            for item in self.nouns
            if self.initial[_flag(item, goal.bit)]
            and self.initial[_parent(item)] != goal.holder
        ]
        pending = [(key, value, None) for key, value in targets]
        seen, actions = set(), {}
        while pending:
            key, value, _ = task = pending.pop()
            if task in seen or (key != ROOM and self.initial.get(key) == value):
                continue
            seen.add(task)
            writers = self._moves(value) if key == ROOM else self._writers(*task)
            for action in writers:
                pending.extend(action.dependencies())
                identity = (action.requires, action.effect)
                if identity not in actions or len(action.text) < len(
                    actions[identity].text
                ):
                    actions[identity] = action
        return targets, list(actions.values())


def _advance(solver, state, actions, step):
    current = [z3.Bool(f"command_{step}_{i}") for i in range(len(actions))]
    solver.add(z3.PbEq([(b, 1) for b in current], 1))
    for enabled, action in zip(current, actions):
        for key, value, positive in action.requires:
            guard = state[key, value]
            solver.add(z3.Implies(enabled, guard if positive else z3.Not(guard)))
    _frames(solver, state, zip(current, actions), step)
    return current


def _frames(solver, state, commands, step):
    writes = defaultdict(list)
    changes = defaultdict(list)
    for enabled, action in commands:
        writes[action.effect].append(enabled)
        changes[action.effect[0]].append(enabled)
    changed = {key: z3.Or(bs) for key, bs in changes.items()}
    for i, (atom, before) in enumerate(state.items()):
        if atom[0] in changed:
            after = z3.Bool(f"state_{step}_{i}")
            keep = z3.And(before, z3.Not(changed[atom[0]]))
            solver.add(after == z3.Or(keep, *writes[atom]))
            state[atom] = after


def solve(initial, targets, actions, bound):
    """Check successive lengths with exact-one commands and explanatory frames."""
    if not actions or not targets:
        return []
    solver = z3.Solver()
    atoms = set(targets)
    for action in actions:
        atoms.update((key, value) for key, value, _ in action.requires)
    state = {
        (key, value): z3.BoolVal(initial.get(key, 0) == value)
        for key, value in sorted(atoms)
    }
    choices = []
    for step in tqdm(range(1, bound + 1), desc="Z3 transfer horizons", unit="turn"):
        choices.append(_advance(solver, state, actions, step))
        result = solver.check(z3.Or([state[atom] for atom in targets]))
        if result == z3.unknown:
            raise RuntimeError(solver.reason_unknown())
        if result == z3.sat:
            model = solver.model()
            return [
                a
                for row in choices
                for b, a in zip(row, actions)
                if z3.is_true(model.eval(b))
            ]
    return []

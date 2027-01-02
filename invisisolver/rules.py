"""Extract guarded state changes from compact ZIL and price what each one requires.

A rule is one state change or ending with the tests that guard it. A test costs nothing when
the initial state or the player's choice of action meets it, and otherwise what its cheapest
achieving rule costs. Endings are then explained by the cheapest chain of rules behind them.
"""

from collections import Counter, defaultdict
from dataclasses import dataclass
from itertools import chain
import json
from math import inf

from tqdm import tqdm

from .cone import TOP, Cone
from .zil import Form, Group, GVal, LVal, Text, command, numbered

ESCAPES = frozenset(("RTRUE", "RFALSE", "RETURN", "AGAIN", "QUIT", "RESTART", "PRINTR"))
BUMPS = frozenset(("INC", "DEC", "IGRTR?", "DLESS?"))


@dataclass(frozen=True)
class Literal:
    """A test and the outcome a rule needs from it."""

    atom: tuple
    wanted: bool


@dataclass(frozen=True)
class Rule:
    """A state change or ending, where it is and the tests that guard it."""

    routine: str
    effect: tuple
    conditions: tuple
    text: str = ""


def show(item):
    """ZIL text of an item."""
    if isinstance(item, Form):
        return "<" + " ".join(show(child) for child in item) + ">"
    if isinstance(item, Group):
        return "(" + " ".join(show(child) for child in item) + ")"
    if isinstance(item, GVal):
        return "," + item.name
    if isinstance(item, LVal):
        return "." + item.name
    return f'"{item}"' if isinstance(item, Text) else str(item)


def mentions(part, wanted):
    """Whether a nested tuple contains one of the wanted terms."""
    if isinstance(part, Literal):
        return mentions(part.atom, wanted)
    if not isinstance(part, tuple):
        return False
    return part in wanted or any(mentions(child, wanted) for child in part)


class Rules:  # pylint: disable=too-many-instance-attributes
    """The rules of a program, with the cost of each and of each routine's entry."""

    def __init__(self, program, cone=None):
        self.program = program
        self.cone = cone or Cone(program).run()
        self.inputs = frozenset(("G", number) for number in self.cone.inputs)
        self.rules = []
        self.calls = defaultdict(list)
        self.routine = None
        self.text = ""
        for name in tqdm(sorted(self.cone.reached), unit="routine", desc="rules"):
            self.cone.analyse(name)
            self.routine, self.text = name, ""
            self._block(program.routines[name].body, ())
        self.entry = {name: (0 if name in self.cone.roots else inf) for name in self.cone.reached}
        self.cost = [inf] * len(self.rules)
        self.achievers = {}
        self._solve()

    def _term(self, item):
        """An operand as a constant set, a global, an object's parent or opaque text."""
        if isinstance(item, GVal) and numbered(item.name, "G") is not None:
            return ("G", numbered(item.name, "G"))
        if isinstance(item, Form):
            return ("LOC", self._term(item[1])) if item.head == "LOC" else ("X", show(item))
        values = self.cone.value(item)
        return ("X", f"{self.routine}{show(item)}") if values is TOP else ("K", values)

    def _values(self, term):
        if term[0] == "K":
            return term[1]
        return self.cone.held(term[1]) if term[0] == "G" else TOP

    def _meet(self, left, right):
        left, right = self._values(left), self._values(right)
        return left is TOP or right is TOP or bool(left & right)

    def _literals(self, test, wanted):
        """The conjunction of literals that gives a test the wanted outcome."""
        if test == "T":
            return ()
        head = test.head if isinstance(test, Form) else None
        if head in ("NOT", "ZERO?"):
            return self._literals(test[1], not wanted)
        if head in ("AND", "OR"):
            parts = tuple(chain.from_iterable(self._literals(part, wanted) for part in test[1:]))
            if (head == "AND") == wanted or len(parts) < 2:
                return parts
            return (Literal(("ANY", parts), True),)
        terms = [self._term(part) for part in test[1:]] if head else []
        if head == "FSET?":
            atom = ("A", *terms)
        elif head == "IN?":
            atom = ("IN", *terms)
        elif head == "EQUAL?" and all(term[0] == "K" for term in terms[1:]):
            known = ("K", frozenset().union(*(term[1] for term in terms[1:])))
            atom = ("IN", terms[0][1], known) if terms[0][0] == "LOC" else ("EQ", terms[0], known)
        elif head in ("EQUAL?", "G?", "L?"):
            atom = ("CMP", head, *terms)
        elif head in self.program.routines:
            atom = ("CALL", str(head), *terms)
        else:
            atom = ("T", self._term(test))
        return (Literal(atom, wanted),)

    def _block(self, statements, conditions):
        for statement in statements:
            conditions = self._visit(statement, conditions)

    def _visit(self, item, conditions):
        """Record the rules in an item; return the conditions that hold after it."""
        if isinstance(item, Text):
            self.text = str(item)
        if not isinstance(item, (Form, Group)):
            return conditions
        head = item.head if isinstance(item, Form) else None
        if head == "COND":
            return self._cond(item, conditions)
        if head in ("REPEAT", "PROG"):
            start = next(i for i, part in enumerate(item) if isinstance(part, Group))
            self._block(item[start + 1 :], conditions)
            return conditions
        for child in item[1:] if head else item:
            self._visit(child, conditions)
        if head:
            self._effect(item, conditions)
        return conditions

    def _cond(self, item, conditions):
        earlier, after, leaving = (), conditions, True
        for clause in item[1:]:
            self._visit(clause[0], conditions + earlier)
            self._block(clause[1:], conditions + earlier + self._literals(clause[0], True))
            refused = self._literals(clause[0], False)
            earlier += refused
            last = clause[-1] if len(clause) > 1 else None
            leaving = leaving and isinstance(last, Form) and last.head in ESCAPES
            if leaving:
                after += refused
        return after

    def _effect(self, item, conditions):
        head = item.head
        effect = None
        if head in ("SETG", *BUMPS):
            number = numbered(item[1], "G")
            if number is not None:
                effect = ("G", number, self.cone.value(item[2]) if head == "SETG" else TOP)
        elif head in ("FSET", "FCLEAR"):
            effect = ("A", self._term(item[1]), self._term(item[2]), head == "FSET")
        elif head == "MOVE":
            effect = ("L", self._term(item[1]), self._term(item[2]))
        elif head == "REMOVE":
            effect = ("L", self._term(item[1]), ("K", frozenset((0,))))
        elif head in ("PUT", "PUTB", "PUTP"):
            effect = ("W", show(item[1]), show(item[2]))
        elif head in ("QUIT", "RESTART"):
            effect = ("END", str(head))
        elif head in self.program.routines and head != "GO":
            self.calls[str(head)].append((self.routine, conditions))
        if effect:
            self.rules.append(Rule(self.routine, effect, conditions, self.text))

    def chosen(self, literal):
        """Whether the player's choice of action decides a literal."""
        return mentions(literal, self.inputs)

    def _start(self, term):
        """The initial value of a term, or None when the story text does not fix it."""
        if term[0] == "K" and len(term[1]) == 1 and isinstance(next(iter(term[1])), int):
            return next(iter(term[1]))
        if term[0] == "G" and self.program.globals is not None:
            return self.program.word(self.program.globals + 2 * term[1])
        return None

    def holds(self, literal):
        """Whether the initial state gives a literal its wanted outcome."""
        kind, *terms = literal.atom
        if kind == "ANY":
            return any(self.holds(part) for part in terms[0])
        found = None
        if kind in ("T", "EQ") and self._start(terms[0]) is not None:
            word = self._start(terms[0])
            found = word != 0 if kind == "T" else word in terms[1][1]
        elif kind == "CMP" and None not in (words := [self._start(term) for term in terms[1:]]):
            left, *rest = [word - 0x10000 if word > 0x7FFF else word for word in words]
            tests = {"G?": left.__gt__, "L?": left.__lt__, "EQUAL?": left.__eq__}
            found = any(map(tests[terms[0]], rest))
        elif kind in ("A", "IN") and all(term[0] == "K" for term in terms):
            things = [self.program.things[n] for n in terms[0][1] if n in self.program.things]
            if kind == "A" and things:
                found = all(flag in thing.flags for thing in things for flag in terms[1][1])
            elif things:
                parents = [getattr(self.program.objects.get(t.parent), "number", 0) for t in things]
                found = all(parent in terms[1][1] for parent in parents)
        return found is not None and found == literal.wanted

    def achieves(self, effect, literal):  # pylint: disable=too-many-return-statements
        """Whether an effect can give a literal its wanted outcome."""
        kind, *terms = literal.atom
        wanted = literal.wanted
        if kind == "A" and effect[0] == "A":
            return effect[3] == wanted and all(map(self._meet, terms, effect[1:3]))
        if kind == "IN" and effect[0] == "L" and self._meet(terms[0], effect[1]):
            moved, parents = self._values(effect[2]), self._values(terms[1])
            if moved is TOP or parents is TOP:
                return True
            return bool(moved & parents) if wanted else not moved <= parents
        if effect[0] != "G" or ("G", effect[1]) not in terms:
            return False
        if kind == "T" and effect[2] is not TOP:
            return any(effect[2] - {0}) if wanted else 0 in effect[2]
        if kind == "EQ" and effect[2] is not TOP:
            return bool(effect[2] & terms[1][1]) if wanted else not effect[2] <= terms[1][1]
        return True

    def price(self, literal):
        """The cost of a literal: nothing, its cheapest achieving rule, or one when opaque."""
        if self.chosen(literal) or self.holds(literal):
            return 0
        if literal.atom[0] == "ANY":
            return min(self.price(part) for part in literal.atom[1])
        if literal not in self.achievers:
            self.achievers[literal] = [
                index
                for index, rule in enumerate(self.rules)
                if self.achieves(rule.effect, literal)
            ]
        return min((self.cost[index] for index in self.achievers[literal]), default=1)

    def _solve(self):
        with tqdm(unit="pass", desc="costs") as progress:
            changed = True
            while changed:
                changed = False
                for callee, sites in self.calls.items():
                    for caller, conditions in sites:
                        found = self.entry[caller] + sum(map(self.price, conditions))
                        if found < self.entry.get(callee, inf):
                            self.entry[callee], changed = found, True
                for index, rule in enumerate(self.rules):
                    found = 1 + self.entry[rule.routine] + sum(map(self.price, rule.conditions))
                    if found < self.cost[index]:
                        self.cost[index], changed = found, True
                progress.update()

    def needs(self, conditions):
        """The literals among conditions that neither the start nor the action meets."""
        return [c for c in conditions if not self.chosen(c) and not self.holds(c)]

    def site(self, routine):
        """The cheapest call of a routine: its caller and conditions, or None for a root."""
        sites = [
            (self.entry[caller] + sum(map(self.price, conditions)), caller, conditions)
            for caller, conditions in self.calls.get(routine, ())
        ]
        if routine in self.cone.roots or not sites:
            return None
        return min(sites, key=lambda found: found[0])[1:]

    def plan(self, index, seen=None):
        """The cheapest chain of rules behind a rule, as nested dictionaries."""
        seen = set() if seen is None else seen
        rule = self.rules[index]
        seen.add(index)
        conditions, routine, path = list(rule.conditions), rule.routine, [rule.routine]
        while (found := self.site(routine)) is not None and found[0] not in path:
            routine = found[0]
            path.append(routine)
            conditions += found[1]
        steps = []
        for literal in dict.fromkeys(self.needs(conditions)):
            step = {"needs": describe(literal), "cost": self.price(literal)}
            best = min(self.achievers.get(literal, ()), key=self.cost.__getitem__, default=None)
            if best is not None and best not in seen and self.cost[best] < inf:
                step["by"] = self.plan(best, seen)
            steps.append(step)
        return {
            "rule": describe(rule.effect),
            "routine": " < ".join(path),
            "cost": self.cost[index],
            "action": [describe(c) for c in dict.fromkeys(conditions) if self.chosen(c)],
            "steps": steps,
        }

    def summary(self):
        """Rule counts by kind and by number of unmet conditions, and a plan per ending."""
        endings = [i for i, rule in enumerate(self.rules) if rule.effect[0] == "END"]
        unmet = Counter(len(self.needs(rule.conditions)) for rule in self.rules)
        return {
            "rules": dict(Counter(rule.effect[0] for rule in self.rules)),
            "unmet_conditions": dict(sorted(unmet.items())),
            "unreachable": sum(cost == inf for cost in self.cost),
            "endings": [
                {"text": self.rules[i].text[:70], **self.plan(i)}
                for i in sorted(endings, key=self.cost.__getitem__)
                if self.cost[i] < inf
            ],
        }


def describe(part):
    """A literal, effect or term as short text."""
    if isinstance(part, Literal):
        return ("" if part.wanted else "not ") + describe(part.atom)
    if isinstance(part, frozenset):
        return "{" + ",".join(str(value) for value in sorted(part, key=str)) + "}"
    if isinstance(part, tuple) and part and part[0] in ("K", "X"):
        return describe(part[1])
    if isinstance(part, tuple) and part and part[0] == "G":
        return "G" + " ".join(describe(child) for child in part[1:])
    if isinstance(part, tuple):
        return "(" + " ".join(describe(child) for child in part) + ")"
    return "any" if part is TOP else str(part)


def render(plan, depth=0):
    """Lines of an indented plan."""
    pad = "  " * depth
    action = f" when {'; '.join(plan['action'])}" if plan["action"] else ""
    yield f"{pad}{plan['rule']} in {plan['routine']} [cost {plan['cost']}]{action}"
    for step in plan["steps"]:
        yield f"{pad}  needs {step['needs']} [cost {step['cost']}]"
        if "by" in step:
            yield from render(step["by"], depth + 2)


def main():
    """Write the rule summary of a ZIL file as JSON and print the plan of each ending."""
    summary = command(__doc__.splitlines()[0], lambda program, _: Rules(program).summary())
    print(json.dumps({k: v for k, v in summary.items() if k != "endings"}))
    for ending in summary["endings"]:
        print(f"\n== {ending['text']}")
        print("\n".join(render(ending)))


if __name__ == "__main__":
    main()

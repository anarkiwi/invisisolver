"""Factored domain closure and joint backward search on finite assignments."""

from collections import defaultdict, deque
from dataclasses import dataclass
from functools import cache

from tqdm import tqdm

from tools import flow
from tools.domains import closure as close_translation


@cache
def _values(mask):
    """Unpack dense word masks in fixed-width chunks."""
    data = mask.to_bytes((mask.bit_length() + 7) // 8, "little")
    return frozenset(
        8 * i + bit
        for i, byte in enumerate(data)
        if byte
        for bit in range(8)
        if byte & (1 << bit)
    )


@cache
def _mask(values):
    """Pack normalized word guards without quadratic shifts."""
    data = bytearray(flow.SIZE // 8)
    for v in values:
        data[v // 8] |= 1 << (v % 8)
    return int.from_bytes(data, "little")


@cache
def _signed(op, bound, offset):
    """Pull a signed comparison back through a wrapping translation."""
    expr = {"op": op, "args": [{"input": 0}, {"word": bound}]}
    ((_, bits),) = flow.predicates(expr)
    return _values(flow.rotate(bits, -offset))


def _guard_mask(test):
    """Build a word mask for a normalized source constraint."""
    if test is None:
        return flow.ALL
    bits = _mask(test[1])
    return bits if test[2] else flow.ALL ^ bits


@dataclass(frozen=True, slots=True)
class _Words:
    """Packed sets for word-valued search variables with arithmetic producers."""

    bits: int

    def __bool__(self):
        return bool(self.bits)

    def __contains__(self, value):
        return 0 <= value < flow.SIZE and bool(self.bits & (1 << value))

    def intersection(self, values):
        """Accept either a packed goal or a finite guard."""
        bits = values.bits if isinstance(values, _Words) else _mask(frozenset(values))
        return _Words(self.bits & bits)

    def difference(self, values):
        """Remove all words excluded by a negative guard."""
        return _Words(self.bits & ~_mask(values))


def word_domain():
    """Return all V3 word values in the packed regression representation."""
    return _Words(flow.ALL)


def matches(value, test):
    """Evaluate a finite membership or exclusion predicate."""
    return (value in test[1]) == test[2]


def intersect(values, test):
    """Restrict one field without constructing the product of field domains."""
    return values.intersection(test[1]) if test[2] else values.difference(test[1])


def normalize(tests):
    """Intersect memberships and subtract exclusions for each shared variable."""
    grouped = {}
    for key, values, positive in tests:
        if isinstance(values, dict):
            (op,) = values.keys() - {"offset"}
            values = _signed(op, values[op], values.get("offset", 0))
        else:
            values = frozenset(values)
        if key in grouped:
            prior = grouped[key]
            if positive:
                values = intersect(values, prior)
            elif prior[2]:
                values = prior[1] - values
                positive = True
            else:
                values |= prior[1]
        grouped[key] = (key, values, positive)
    return grouped


def satisfies(tests, state):
    """Require known values even when a test excludes a set."""
    try:
        return all(
            (value := state[key]) is not None and matches(value, test)
            for key, test in tests.items()
        )
    except (KeyError, IndexError):
        return False


class Relation:
    """Conjunctive input constraints with simultaneous, sparse assignments."""

    def __init__(self, rule):
        self.guards = normalize(rule.get("guards", ()))
        params = list(rule.get("params", ()))
        if rule.get("actions"):
            params.append(("action", rule["actions"], True))
        self.params = normalize(params)
        self.effects = rule.get("effects", {})
        self.deltas = rule.get("deltas", {})
        if self.deltas.keys() & self.effects.keys():
            raise ValueError("assignment and translation overlap")
        self.gaps = rule.get("gaps", ())

    @classmethod
    def coerce(cls, rule):
        """Accept serialized prefixes and instantiated command relations."""
        return rule if isinstance(rule, cls) else cls(rule)

    def accepts(self, params=None):
        """Omitted parameters are existential, supplied bindings must be complete."""
        if params is None:
            return all(
                values or not positive for _, values, positive in self.params.values()
            )
        return satisfies(self.params, params)

    def forward(self, state, params=None):
        """Return every assignment on a matching input, including idempotent stores."""
        if self.accepts(params) and satisfies(self.guards, state):
            if not self.deltas:
                return self.effects
            try:
                return self.effects | {
                    k: (state[k] + delta) % flow.SIZE
                    for k, delta in self.deltas.items()
                }
            except (KeyError, IndexError):
                return None
        return None

    def preimage(self, goals, domains, params=None):
        """Intersect persistent goals with the source constraints on each field."""
        if not self.accepts(params):
            return None
        before = {}
        for key, values in goals:
            if key in self.effects:
                if self.effects[key] not in values:
                    return None
            else:
                if key in self.deltas:
                    if isinstance(values, _Words):
                        values = _Words(flow.rotate(values.bits, -self.deltas[key]))
                    else:
                        values = {(v - self.deltas[key]) % flow.SIZE for v in values}
                before[key] = before.get(key, domains[key]).intersection(values)
        for key, test in self.guards.items():
            before[key] = intersect(before.get(key, domains[key]), test)
        if not all(before.values()):
            return None
        return frozenset(
            (k, v if isinstance(v, _Words) else frozenset(v))
            for k, v in before.items()
            if v != domains[k]
        )


def compatible(rule):
    """Check existence of a binding for all command constraints."""
    return Relation.coerce(rule).accepts()


class _Transfers:
    """Close each field under its enabled self translations and new constant seeds."""

    def __init__(self, domains):
        self.domains = domains
        self.edges = defaultdict(dict)

    def extend(self, key, seed=0):
        """Take a fixed point over the activated translations of a single field."""
        bits = _mask(frozenset(self.domains[key])) | seed
        while True:
            old = bits
            for shift, mask in self.edges[key].items():
                bits = close_translation(bits, shift, mask)
            if bits == old:
                break
        if bits.bit_count() > len(self.domains[key]):
            self.domains[key] = _values(bits)
            yield key, self.domains[key]

    def apply(self, relation):
        """A later writer can unlock a previously exhausted translation chain."""
        for key, value in relation.effects.items():
            if value not in self.domains[key]:
                if key in self.edges:
                    yield from self.extend(key, 1 << value)
                else:
                    self.domains[key].add(value)
                    yield key, self.domains[key]
        for key, delta in relation.deltas.items():
            edges = self.edges[key]
            sources = _guard_mask(relation.guards.get(key))
            destinations = flow.rotate(sources, delta)
            if destinations & ~edges.get(delta, 0):
                edges[delta] = edges.get(delta, 0) | destinations
                yield from self.extend(key)


def _waves(ready, domains, observe):
    while ready:
        for _ in range(len(ready)):
            yield ready.popleft()
        if observe:
            observe(domains)


def closure(initial, rules, *, observe=None):
    """Fire each assignment once when its last field constraint becomes possible."""
    domains = {key: {value} for key, value in initial.items()}
    transfers = _Transfers(domains)
    waiting = defaultdict(list)
    missing = {}
    ready = deque()
    relations = [Relation.coerce(r) for r in rules]
    for i, relation in enumerate(relations):
        if not relation.accepts():
            continue
        missing[i] = set()
        for key, test in relation.guards.items():
            if not matches(initial[key], test):
                missing[i].add(key)
                waiting[key].append((i, test))
        if not missing[i]:
            ready.append(i)
    for i in _waves(ready, domains, observe):
        for key, values in transfers.apply(relations[i]):
            for j, test in waiting[key]:
                if key in missing[j] and (
                    not values.isdisjoint(test[1])
                    if test[2]
                    else not values.issubset(test[1])
                ):
                    missing[j].remove(key)
                    if not missing[j]:
                        ready.append(j)
    return domains, [i for i, keys in missing.items() if not keys]


def producers(rules, enabled):
    """Index enabled alternatives by assigned field and value."""
    index = defaultdict(set)
    for i in enabled:
        for item in Relation.coerce(rules[i]).effects.items():
            index[item].add(i)
    return index


def regress(goals, rule, domains):
    """Compute the simultaneous preimage, rejecting clobbered sibling goals."""
    return Relation.coerce(rule).preimage(goals, domains)


def witness(current, seen, rules, expanded):
    """Recover forward order and highlight skipped operations."""
    path = []
    while seen[current]:
        current, i = seen[current]
        path.append(i)
    return {
        "status": "witness",
        "rules": path,
        "expanded": expanded,
        "incomplete": [j for j in path if rules[j].gaps],
    }


def _candidates(relations):
    """Index literal producers by value and translated producers only by field."""
    index = defaultdict(lambda: defaultdict(set))
    for i, relation in relations.items():
        for key, value in relation.effects.items():
            index[key][value].add(i)
        for key in relation.deltas:
            index[key][None].add(i)
    return index


def _choices(index, current):
    candidates = set()
    for key, values in current:
        writers = index[key]
        candidates.update(writers.get(None, ()))
        for v, rules in writers.items():
            if v is not None and v in values:
                candidates.update(rules)
    return sorted(candidates)


def search(report, goal, limit):
    """Breadth-first regression with exact duplicate elimination and a work bound."""
    relations = {i: Relation.coerce(report["rules"][i]) for i in report["enabled"]}
    words = {k for r in relations.values() for k in r.deltas}
    domains = {
        k: _Words(_mask(frozenset(v))) if k in words else frozenset(v)
        for k, v in report["domains"].items()
    }
    index = _candidates(relations)
    if absent := [k for k, v in goal.items() if v not in domains[k]]:
        return {"status": "outside domains", "fields": absent, "expanded": 0}
    queue = deque(
        [
            frozenset(
                (k, _Words(1 << v) if k in words else frozenset([v]))
                for k, v in goal.items()
            )
        ]
    )
    seen = {queue[0]: None}
    with tqdm(desc="regression", unit="state") as progress:
        while queue and progress.n < limit:
            current = queue.popleft()
            if all(report["initial"][k] in values for k, values in current):
                return witness(current, seen, relations, progress.n)
            progress.update()
            for i in _choices(index, current):
                before = relations[i].preimage(current, domains)
                if before is not None and before not in seen:
                    seen[before] = (current, i)
                    queue.append(before)
        return {"status": "bounded" if queue else "exhausted", "expanded": progress.n}

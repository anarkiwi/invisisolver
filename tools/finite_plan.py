"""Factored domain closure and joint backward search on finite assignments."""

from collections import defaultdict, deque

from tqdm import tqdm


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
            return self.effects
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
                before[key] = before.get(key, domains[key]).intersection(values)
        for key, test in self.guards.items():
            before[key] = intersect(before.get(key, domains[key]), test)
        if not all(before.values()):
            return None
        return frozenset(
            (k, frozenset(v)) for k, v in before.items() if v != domains[k]
        )


def compatible(rule):
    """Check existence of a binding for all command constraints."""
    return Relation.coerce(rule).accepts()


def closure(initial, rules):
    """Fire each assignment once when its last field constraint becomes possible."""
    domains = {key: {value} for key, value in initial.items()}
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
    while ready:
        i = ready.popleft()
        for key, value in relations[i].effects.items():
            if value in domains[key]:
                continue
            domains[key].add(value)
            for j, test in waiting[key]:
                if key in missing[j] and matches(value, test):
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


def search(report, goal, limit):
    """Breadth-first regression with exact duplicate elimination and a work bound."""
    domains = {k: frozenset(v) for k, v in report["domains"].items()}
    relations = {i: Relation.coerce(report["rules"][i]) for i in report["enabled"]}
    index = producers(relations, report["enabled"])
    if absent := [k for k, v in goal.items() if v not in domains[k]]:
        return {"status": "outside domains", "fields": absent, "expanded": 0}
    queue = deque([frozenset((k, frozenset([v])) for k, v in goal.items())])
    seen = {queue[0]: None}
    with tqdm(desc="regression", unit="state") as progress:
        while queue and progress.n < limit:
            current = queue.popleft()
            if all(report["initial"][k] in values for k, values in current):
                return witness(current, seen, relations, progress.n)
            progress.update()
            choices = {i for k, values in current for v in values for i in index[k, v]}
            for i in sorted(choices):
                before = relations[i].preimage(current, domains)
                if before is not None and before not in seen:
                    seen[before] = (current, i)
                    queue.append(before)
        return {"status": "bounded" if queue else "exhausted", "expanded": progress.n}

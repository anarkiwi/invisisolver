"""Factored domain closure and joint backward search on finite assignments."""

from collections import defaultdict, deque

from tqdm import tqdm


def matches(value, test):
    """Evaluate a finite membership or exclusion predicate."""
    return (value in test[1]) == test[2]


def intersect(values, test):
    """Restrict one field without constructing the product of field domains."""
    return values.intersection(test[1]) if test[2] else values.difference(test[1])


def compatible(rule):
    """A single assignment must satisfy all tests on each command parameter."""
    allowed = {}
    denied = defaultdict(set)
    if rule.get("actions"):
        allowed["action"] = set(rule["actions"])
    for key, values, positive in rule.get("params", ()):
        if positive:
            allowed.setdefault(key, set(values)).intersection_update(values)
        else:
            denied[key].update(values)
    return all(values - denied[key] for key, values in allowed.items())


def closure(initial, rules):
    """Fire each assignment once when its last field constraint becomes possible."""
    domains = {key: {value} for key, value in initial.items()}
    waiting = defaultdict(list)
    missing = {}
    ready = deque()
    for i, rule in ((i, r) for i, r in enumerate(rules) if compatible(r)):
        groups = defaultdict(list)
        for test in rule["guards"]:
            groups[test[0]].append(test)
        missing[i] = set(groups)
        for key, tests in groups.items():
            if all(matches(initial[key], t) for t in tests):
                missing[i].remove(key)
            else:
                waiting[key].append((i, tests))
        if not missing[i]:
            ready.append(i)
    while ready:
        i = ready.popleft()
        for key, value in rules[i]["effects"].items():
            if value in domains[key]:
                continue
            domains[key].add(value)
            for j, tests in waiting[key]:
                if key in missing[j] and all(matches(value, t) for t in tests):
                    missing[j].remove(key)
                    if not missing[j]:
                        ready.append(j)
    return domains, [i for i, keys in missing.items() if not keys]


def producers(rules, enabled):
    """Index enabled alternatives by assigned field and value."""
    index = defaultdict(set)
    for i in enabled:
        for item in rules[i]["effects"].items():
            index[item].add(i)
    return index


def regress(goals, rule, domains):
    """Compute the simultaneous preimage, rejecting clobbered sibling goals."""
    before = dict(goals)
    for key, value in rule["effects"].items():
        if key in before and value not in before.pop(key):
            return None
    for test in rule["guards"]:
        key = test[0]
        values = intersect(before.get(key, domains[key]), test)
        if not values:
            return None
        if values != domains[key]:
            before[key] = frozenset(values)
    return frozenset(before.items())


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
        "incomplete": [j for j in path if rules[j].get("gaps")],
    }


def search(report, goal, limit):
    """Breadth-first regression with exact duplicate elimination and a work bound."""
    rules = report["rules"]
    domains = {k: frozenset(v) for k, v in report["domains"].items()}
    index = producers(rules, report["enabled"])
    absent = [k for k, v in goal.items() if v not in domains[k]]
    if absent:
        return {"status": "outside domains", "fields": absent, "expanded": 0}
    start = frozenset((k, frozenset([v])) for k, v in goal.items())
    queue = deque([start])
    seen = {start: None}
    with tqdm(desc="regression", unit="state") as progress:
        while queue and progress.n < limit:
            current = queue.popleft()
            if all(report["initial"][k] in values for k, values in current):
                return witness(current, seen, rules, progress.n)
            progress.update()
            choices = {i for k, values in current for v in values for i in index[k, v]}
            for i in sorted(choices):
                before = regress(current, rules[i], domains)
                if before is not None and before not in seen:
                    seen[before] = (current, i)
                    queue.append(before)
        return {"status": "bounded" if queue else "exhausted", "expanded": progress.n}

"""Regress joint goals and recover causal order from grounded operators."""

from collections import defaultdict
import logging

import networkx as nx
from tqdm import tqdm

from tools import location_plan


def link(graph, a, b, kind, key):
    """Retain all justifications for a precedence edge."""
    if a != b:
        if not graph.has_edge(a, b):
            graph.add_edge(a, b)
        graph[a][b].setdefault(kind, []).append(key)


def dependencies(actions):
    """Protect every observed read from competing writes on either side."""
    graph = nx.DiGraph()
    graph.add_nodes_from(actions)
    latest = {}
    readers = defaultdict(set)
    for i, action in actions.items():
        for key in action["needs"]:
            if key in latest:
                link(graph, latest[key], i, "supports", key)
            readers[key].add(i)
        for key in action["effects"]:
            if key in latest:
                link(graph, latest[key], i, "overwrites", key)
            for reader in readers.pop(key, ()):
                link(graph, reader, i, "protects", key)
            latest[key] = i
    return graph


def causal_order(steps):
    """Give repeated actions distinct occurrences and protect location and counters."""
    actions = {}
    for i, arc in enumerate(steps):
        rule = arc.rule
        delta = set(rule.get("deltas", {}))
        reads = {g[0] for g in rule.get("guards", ())} | delta | {"@room"}
        writes = set(rule.get("effects", {})) | delta
        if arc.source != arc.target:
            writes.add("@room")
        actions[i] = {"needs": sorted(reads), "effects": sorted(writes)}
    return dependencies(actions)


def macro_arc(rank, operator, goal):
    """Keep abstract resources separate from VM object containment fields."""
    name, operation, inputs, outputs, *removed = operator
    effects = {f"fact:{k}": 1 for k in outputs}
    if removed:
        (deleted,) = removed
        effects.update({f"fact:{k}": 0 for k in deleted})
    if name == goal:
        effects["@goal"] = 1
    return location_plan.Arc(
        0,
        0,
        {
            "name": name,
            "operation": operation,
            "rank": rank,
            "guards": [(f"fact:{k}", [1], True) for k in sorted(inputs)],
            "effects": effects,
        },
    )


def mandatory(arcs, initial):
    """Trace single-producer monotone goals without enumerating independent subsets."""
    writers = {}
    for i, arc in enumerate(arcs):
        for key, value in arc.rule["effects"].items():
            if not value or key in writers:
                return None
            writers[key] = i
    graph = nx.DiGraph()
    pending = ["@goal"]
    while pending:
        key = pending.pop()
        if key not in writers:
            raise ValueError((key, "exhausted"))
        i = writers[key]
        if i in graph:
            continue
        needs = [g[0] for g in arcs[i].rule["guards"] if g[0] not in initial]
        graph.add_node(i, needs=needs)
        pending.extend(needs)
    for i, needs in graph.nodes(data="needs"):
        graph.add_edges_from((writers[k], i) for k in needs)
    if not nx.is_directed_acyclic_graph(graph):
        raise ValueError(("cycle", "exhausted"))
    return named_order([arcs[i] for i in nx.topological_sort(graph)])


def schedule(operators, goal, initial=(), limit=10000):
    """Select a minimum-length sequence of macros with add/delete effects."""
    arcs = [macro_arc(i, op, goal) for i, op in enumerate(operators)]
    state = {f"fact:{k}": 1 for k in initial}
    if limit >= len(arcs) and (direct := mandatory(arcs, state)) is not None:
        return direct
    for arc in arcs:
        for field in {g[0] for g in arc.rule["guards"]} | arc.rule["effects"].keys():
            state.setdefault(field, 0)
    state["@goal"] = 0
    table = location_plan.Table(arcs, state)
    plan = table.solve(0, 0, [("@goal", [1], True)], limit)
    if "path" not in plan:
        raise ValueError((goal, plan["status"]))
    return named_order([table.arcs[i] for i in plan["path"]])


def named_order(steps):
    """Break ties between independent occurrences in declaration order."""
    order = causal_order(steps)
    graph = nx.DiGraph()
    names = {}
    for i in sorted(order, key=lambda j: steps[j].rule["rank"]):
        rule = steps[i].rule
        name = rule["name"]
        names[i] = name if name not in graph else f"{name}#{i}"
        graph.add_node(names[i], operation=rule["operation"])
    for i, j, data in sorted(
        order.edges(data=True), key=lambda edge: steps[edge[1]].rule["rank"]
    ):
        fields = sorted(
            {k.removeprefix("fact:") for keys in data.values() for k in keys}
        )
        graph.add_edge(names[i], names[j], fields=fields)
    return graph


def retry(run, operation, advance, *, rejected=()):
    """Discard an unsuccessful branch and advance from the last safe prompt."""
    name = operation.__name__
    while True:
        checkpoint = run.save(name)
        count = len(run.commands)
        try:
            if operation(run) is not False:
                return
        except rejected as exc:
            logging.debug("rejected %s: %s", name, exc)
        run.restore(name, checkpoint)
        advance(run)
        if len(run.commands) <= count:
            raise ValueError(("retry made no progress", name))


def dispatch(graph, step, priority, idle):
    """Offer ready jobs until one advances, releasing consumers on completion."""
    depth = {}
    for name in reversed(list(nx.topological_sort(graph))):
        depth[name] = 1 + max((depth[n] for n in graph[name]), default=0)
    rank = {name: i for i, name in enumerate(graph)}
    pending = dict(graph.in_degree())
    ready = {name for name, count in pending.items() if not count}

    def key(name):
        score = (
            priority(name, graph.nodes[name]["operation"], depth[name])
            if priority
            else ()
        )
        return score, rank[name]

    while ready:
        for name in sorted(ready, key=key):
            result = step(name, graph.nodes[name]["operation"])
            if result is None:
                continue
            if result:
                ready.remove(name)
                for child in graph[name]:
                    pending[child] -= 1
                    if not pending[child]:
                        ready.add(child)
                yield name
            break
        else:
            if idle is None:
                raise ValueError(("no runnable objective", sorted(ready, key=key)))
            idle()


def execute(graph, run, step, *, priority=None, report=None):
    """Record completed operations in the accepted history, excluding rolled-back probes.

    A step returns True for completion, False for work in progress, or None
    when the operation must defer to another ready job or a clock tick.
    """
    history = []
    with tqdm(total=len(graph), unit="objective") as progress:
        for name in dispatch(graph, step, priority, getattr(run, "idle", None)):
            progress.set_description(str(name))
            history.append([name, len(run.commands)])
            progress.update()
    if report is not None:
        report.update(dependencies=list(graph.edges(data=True)), objectives=history)
    return history


def collect(run, providers, goal, holder, report=None):
    """Regress an inventory goal and check custody before and after each operation.

    Integers denote children of the holder, pairs specify (item, parent). Strings
    denote milestones established by a domain operation.
    """
    finish, items = goal

    def normalize(keys):
        return {(k, holder) if isinstance(k, int) else k for k in keys}

    jobs = {
        fn: (normalize(needs), normalize(outputs))
        for fn, (needs, outputs) in {**providers, finish: (items, set())}.items()
    }

    def fact(key):
        return key if isinstance(key, str) else f"parent:{key[0]}={key[1]}"

    def missing(resources):
        return {
            k for k in resources if isinstance(k, tuple) and run.parent(k[0]) != k[1]
        }

    resources = {k for needs, _ in jobs.values() for k in needs if isinstance(k, tuple)}
    graph = schedule(
        (
            (fn.__name__, fn, set(map(fact, needs)), set(map(fact, outputs)))
            for fn, (needs, outputs) in jobs.items()
        ),
        finish.__name__,
        {fact(pair) for pair in resources - missing(resources)},
    )

    def check(name, resources):
        if absent := missing(resources):
            raise ValueError(("missing inventory", name, sorted(absent)))

    def step(name, operation):
        needs, outputs = jobs[operation]
        check(name, needs)
        operation(run)
        check(name, outputs)
        return True

    execute(graph, run, step, report=report)
    return run.commands

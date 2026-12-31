"""Fixed-point feasibility and cardinality planning over finite-domain transitions."""

from collections import defaultdict
from functools import cache

import z3
from tqdm import tqdm

from .effects import ROOM
from .legs import Network


def _lights(keys, actor, bit):
    return [
        (("parent", item), actor, (kind, item, bit))
        for kind, item, *args in (k for k in keys if len(k) > 1)
        if kind == "flag" and args == [bit] and ("parent", item) in keys
    ]


def feasible(initial, actions):
    """Least fixed point of the delete relaxation. Each supported write persists."""
    known = defaultdict(set)
    for k, v in initial.items():
        known[k].add(v)
    for a in actions:
        for k, v in a.writes:
            known[k].add(initial.get(k, 0))
    waiting = defaultdict(set)
    pending = set(range(len(actions)))
    active = set()

    def possible(k, v, positive):
        if k[0] == "count_lt":
            return True
        return any((x == v) == positive for x in known.get(k, (0,)))

    while pending:
        i = pending.pop()
        if i in active:
            continue
        for guard in actions[i].requires:
            if guard.key[0] != "light" and not possible(*guard):
                waiting[guard.key].add(i)
                break
        else:
            active.add(i)
            for k, v in actions[i].writes:
                if v not in known[k]:
                    known[k].add(v)
                    pending.update(waiting.pop(k, ()))
    return [actions[i] for i in sorted(active)]


def _domains(initial, targets, actions):
    keys = set(targets)
    dynamic = {k for a in actions for k, _ in a.writes}
    for action in actions:
        for k, v, _ in action.requires:
            if k[0] == "count_lt":
                keys.update((p, k[1]) for p in initial if p[0] == "parent")
            elif k[0] == "light":
                for p, actor, light in _lights(initial, *k[1:]):
                    if initial[light] or light in dynamic:
                        keys.update([(p, actor), (light, 1)])
            else:
                keys.add((k, v))
    return {
        atom: z3.BoolVal(initial.get(atom[0], 0) == atom[1]) for atom in sorted(keys)
    }


def _holds(state, key, value, positive):
    if key[0] == "count_lt":
        items = [
            (x, 1) for (k, v), x in state.items() if k[0] == "parent" and v == key[1]
        ]
        result = z3.PbLe(items, key[2] - 1) == bool(value)
    elif key[0] == "light":
        result = z3.Or(
            [
                z3.And(x, state.get((("flag", k[1], key[2]), 1), False))
                for (k, v), x in state.items()
                if k[0] == "parent" and v == key[1]
            ]
        )
    else:
        result = state[key, value]
    return result if positive else z3.Not(result)


def _producers(a, initial, known, active):
    more = set()
    for k, v, pos in a.requires:
        if k[0] == "light":
            for parent, actor, light in _lights(initial, *k[1:]):
                if initial[light] or light in known:
                    more.update([(parent, actor), (light, 1)])
        elif k in known:
            if pos:
                more.add((k, v))
            else:
                more.update(
                    (key, val)
                    for b in active
                    for key, val in b.writes
                    if k == key and val != v
                )
    return more


def _trim(initial, targets, active):
    known = {k for a in active for k, _ in a.writes}
    wanted = set(targets)
    seen = set()
    for a in active:
        if a.effect[0] == ROOM:
            wanted.add(a.effect)
    while True:
        more = set()
        for a in active:
            if a in seen or not any(write in wanted for write in a.writes):
                continue
            seen.add(a)
            more.update(_producers(a, initial, known, active))
        if not more - wanted:
            break
        wanted.update(more)
    output = {}
    for a in active:
        if a in seen:
            key = (
                frozenset(
                    g
                    for g in a.requires
                    if g.key in known or g.key[0] in ("light", "count_lt")
                ),
                frozenset(a.writes),
            )
            output.setdefault(key, a)
    return list(output.values())


def _gates(network, state, check):
    for room, alternatives in network.paths.items():
        paths = []
        for guards, sources in alternatives.items():
            at = z3.Or([state[ROOM, start] for start in sources])
            paths.append((z3.simplify(z3.And(at, *map(check, guards))), sources))
        yield room, paths


def _advance(solver, state, network, step):  # pylint: disable=too-many-locals
    actions = network.events
    current = [z3.Bool(f"a{step}_{i}") for i in range(len(actions))]
    solver.add(z3.PbEq([(b, 1) for b in current], 1))
    check = cache(lambda guard: z3.simplify(_holds(state, *guard)))
    gates = dict(_gates(network, state, check))
    access = {r: z3.Or([c for c, _ in group]) for r, group in gates.items()}
    writes = defaultdict(list)
    changes = defaultdict(list)
    for enabled, a in zip(current, actions):
        solver.add(z3.Implies(enabled, access[a.source]))
        for g in a.requires:
            if g.key != ROOM and not z3.is_true(c := check(g)):
                solver.add(z3.Implies(enabled, c))
        for k, v in a.writes:
            writes[k, v].append(enabled)
            changes[k].append(enabled)
        if a.effect[0] != ROOM:
            writes[ROOM, a.source].append(enabled)
            changes[ROOM].append(enabled)
    origins = {v: b for (key, v), b in state.items() if key == ROOM}
    _frames(solver, state, writes, changes, step)
    return current, gates, origins


def _frames(solver, state, writes, changes, step):
    changed = {k: z3.Or(bs) for k, bs in changes.items()}
    for i, (atom, old) in enumerate(state.items()):
        if atom[0] in changed:
            new = z3.Bool(f"v{step}_{i}")
            keep = z3.And(old, z3.Not(changed[atom[0]])) if atom[0] != ROOM else False
            solver.add(new == z3.Or(keep, *writes[atom]))
            state[atom] = new


def _expand(model, network, choices, room):
    for current, gates, _ in choices:
        (index,) = (i for i, b in enumerate(current) if z3.is_true(model.eval(b)))
        action = network.events[index]
        paths = [
            sources[room]
            for c, sources in gates[action.source]
            if room in sources and z3.is_true(model.eval(c))
        ]
        yield from min(paths, key=len)
        yield action
        room = action.effect[1] if action.effect[0] == ROOM else action.source


def _distances(events, current, gates, origins):
    visits = defaultdict(list)
    for action, enabled in zip(events, current):
        visits[action.source].append(enabled)
    costs = defaultdict(list)
    for room, paths in gates.items():
        visit = z3.Or(visits[room])
        for guard, sources in paths:
            for start, path in sources.items():
                costs[len(path)].append(z3.And(visit, origins[start], guard))
    return costs


def _travel(network, choices):
    """Charge the shortest enabled route to the selected event at each step."""
    for current, gates, origins in choices:
        costs = _distances(network.events, current, gates, origins)
        cheaper = z3.BoolVal(False)
        for distance, paths in sorted(costs.items()):
            available = z3.Or(paths)
            if distance:
                yield z3.And(available, z3.Not(cheaper)), distance
            cheaper = z3.Or(cheaper, available)


def _minimax(solver, goal, model, loads, maximum):
    """Minimize the largest of the weighted sums within a known feasible bound."""
    low, high = 0, maximum
    while low < high:
        mid = (low + high) // 2
        cap = z3.And([z3.PbLe(load, mid) for load in loads if load])
        outcome = solver.check(goal, cap)
        if outcome == z3.unknown:
            raise RuntimeError(solver.reason_unknown())
        if outcome == z3.sat:
            model = solver.model()
            high = mid
        else:
            low = mid + 1
    return model


def solve(  # pylint: disable=too-many-arguments,too-many-locals
    initial, targets, actions, bound, count=1, *, stats=None
):
    """Solve simultaneous membership in increasing numbers of effectful commands."""

    if count < 1:
        raise ValueError("positive count required")
    active = feasible(initial, actions)
    actions = _trim(initial, targets, active)
    if stats is not None:
        stats.update(retained=len(actions), feasible=len(active))
    targets = [t for t in targets if any(t in a.writes for a in actions)]
    if not actions or len(targets) < count:
        return []
    network = Network(initial, actions)
    solver = z3.SolverFor("QF_FD")
    state = _domains(initial, targets, actions)
    state.setdefault((ROOM, initial[ROOM]), z3.BoolVal(True))
    if stats is not None:
        stats.update(operators=len(network.events), supported_targets=len(targets))
    choices = []
    limit = initial.get(("limit",))
    loads = []
    for step in tqdm(range(1, bound + 1), desc="Z3 effect horizons", unit="step"):
        choices.append(_advance(solver, state, network, step))
        if limit:
            load = [
                (state[(("parent", j), limit.holder)], weight)
                for j, weight in limit.weights
                if weight and (("parent", j), limit.holder) in state
            ]
            loads.append(load)
            if load:
                solver.add(z3.PbLe(load, limit.maximum))
        goal = z3.PbGe([(state[t], 1) for t in targets], count)
        result = solver.check(goal)
        if result == z3.unknown:
            raise RuntimeError(solver.reason_unknown())
        if result == z3.sat:
            model = solver.model()
            if limit and count > 1:
                model = _minimax(solver, goal, model, loads, limit.maximum)
            plan = list(_expand(model, network, choices, initial[ROOM]))
            if (count == 1 or len(plan) > bound) and len(plan) > step:
                travel = list(_travel(network, choices))
                model = _minimax(solver, goal, model, [travel], len(plan) - step)
                plan = list(_expand(model, network, choices, initial[ROOM]))
            if stats is not None:
                stats.update(effect_steps=step, projected_turns=len(plan))
            return plan if len(plan) <= bound else []
    return []

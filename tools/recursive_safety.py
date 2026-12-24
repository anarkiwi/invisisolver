"""Compose observed fatal callback branches with guarded resource resets."""

from functools import partial

from tools import finite_plan, joint_replay, model, room_history


class Conflict(Exception):
    """A committed prefix reaches a loss call before the goal."""


def fatal_sites(hazards):
    """Bind counter branches to the loss call in the same callback."""
    return {(h["routine"], h["pc"]): h for h in hazards if h["callback"]}


def conflict(sites, turns):
    """Require an observed branch directly to a loss call in the active callback."""
    for i, turn in enumerate(turns):
        for counter in turn["counters"]:
            callback = counter["callback"]
            if not callback:
                continue
            for test in counter["tests"]:
                hazard = sites.get((callback["routine"], test["next_pc"]))
                if hazard:
                    return i, hazard
    return None


def window(compiler, pool, turns, ends):
    """Find the start of the last continuous opportunity before a loss."""
    guards = finite_plan.normalize(
        [*pool["guards"], *compiler.boundaries.get(pool["parent"], ())]
    )
    state = compiler.initial.copy()
    start = None
    available = False
    for i, turn in enumerate(turns):
        state.update((k, v) for k, _, v in model.deltas(turn))
        if not state[pool["reset"]]:
            start = None
        ready = finite_plan.satisfies(guards, state) and any(
            state[f"parent:{obj}"] == pool["parent"] for obj in pool["choices"]
        )
        if not ready:
            available = False
        elif not available and i in ends:
            start = i
            available = True
    return start


class Safety:
    """Reconstruct the suffix when a fatal transition exposes a missing reset."""

    def __init__(self, compiler, report):
        self.compiler = compiler
        self.sites = fatal_sites(report["hazards"]["hazards"])
        self.pools = report["pools"]
        self.repairs = []
        self.ends = {}

    def check(self, turns):
        """Inspect only the validated part of a route or interaction."""
        if failure := conflict(self.sites, turns):
            i, hazard = failure
            for pool in self.pools:
                if pool["reset"] in hazard["deltas"]:
                    start = window(self.compiler, pool, turns[:i], self.ends)
                    if start in self.ends:
                        raise Conflict(self.ends[start], pool, hazard["pc"], i)
            raise ValueError(("unresolved fatal branch", hazard["pc"], i))

    def construct(self, args, graph, steps):
        """Insert a verified producer at an accessible prompt and replan."""
        work = list(steps)
        capacity = sum(len(pool["choices"]) for pool in self.pools)
        while True:
            self.ends.clear()
            try:
                return room_history.construct(args, graph, work, self)
            except Conflict as error:
                index, pool, pc, turn = error.args
                if len(self.repairs) >= capacity:
                    raise ValueError("no remaining reset capacity") from error
                action = partial(joint_replay.consume, self.compiler, pool)
                work.insert(index, (work[index - 1][0], action, None))
                self.repairs.append(
                    {"pc": pc, "turn": turn, "after": index, "field": pool["reset"]}
                )

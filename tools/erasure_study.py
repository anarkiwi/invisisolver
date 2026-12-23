"""Delete supported operators and their incident constraints before regression."""

from collections import Counter, defaultdict
from functools import cache
import json

import networkx as nx

from tools import (
    ablation,
    action_audit,
    action_model,
    constraints,
    demands,
    erase,
    operator_study,
    panel,
    rebuild_moves,
    regenerate,
    repair_study,
    turns,
)


def groups(rows, singles):
    """Keep all supported slots, including unused probes, in the joint case."""
    classes = defaultdict(list)
    for i, (kind, _) in turns.compile_outcomes(rows).items():
        classes[kind].append(i)
    result = {"joint": sorted(i for ids in classes.values() for i in ids)}
    if not result["joint"]:
        raise ValueError("no supported operators")
    if len(classes) > 1:
        result.update(classes)
    if singles:
        result.update({f"rule-{i}": [i] for i in result["joint"]})
    return result


def fragments(model):
    """Measure loss of connectivity and the remaining terminal dependency closure."""
    graph = constraints.graph(model["rules"])
    goals = [r["id"] for r in model["rules"] if r["goal"]]
    relevant = set(goals)
    for i in goals:
        relevant.update(nx.ancestors(graph, i))
    return {
        "components": nx.number_weakly_connected_components(graph),
        "terminal_closure": len(relevant) if goals else None,
    }


def _connect(model, parents):
    rules = model["rules"]
    order = constraints.graph(rules)
    forced = constraints.infer(rules, parents)
    order.add_edges_from(forced)
    cyclic = {
        i for c in nx.strongly_connected_components(order) if len(c) > 1 for i in c
    }
    joins = [
        (p, q)
        for p, q in forced
        if not (p in cyclic and q in cyclic) and p not in rules[q]["requires"]
    ]
    if not joins:
        return model
    graph = constraints.graph(rules)
    graph.add_edges_from(joins)
    return constraints.Reachability(graph).project(model)


def rebuild(reduced, boot, goal, story, compiled):
    """Only story data, surviving rules, opening state and task enter inference."""
    parents = {obj: v for (obj, f, _), v in boot.items() if f == 4}
    moved, travel = rebuild_moves.recover(reduced, parents, compiled)
    result, objects = regenerate.recover(
        _connect(moved, parents), boot, goal, story, compiled[1]
    )
    return result, {
        "before": fragments(reduced),
        "after": fragments(result),
        "travel": travel,
        "objects": objects,
        "proposals": result["rules"][len(reduced["rules"]) :],
    }


def evaluator(args, game, full, tasks, compiled):
    """Use the same native trial budget for deletion and reconstruction."""

    @cache
    def boot(seed):
        return demands.initial(
            args.story, panel.replay_trace(args.solver, args.story, seed, [])
        )

    @cache
    def control(seed):
        row = operator_study.score(
            args, game, dict(full, seed=seed), tasks[seed], "intact"
        )
        if not row["solved"] or row["executed"] != tasks[seed][1]:
            raise ValueError("intact control did not reproduce")
        return row

    @cache
    def trial(seed, ids, restore):
        reduced = erase.remove(dict(full, seed=seed), ids)
        if not restore:
            return operator_study.score(args, game, reduced, tasks[seed], "removed")
        candidate, info = rebuild(
            reduced, boot(seed), tasks[seed][0], args.story, compiled
        )
        if candidate == reduced:
            row = trial(seed, ids, False)
        else:
            row = operator_study.score(
                args, game, candidate, tasks[seed], "reconstructed"
            )
        metrics = erase.measure(full, ids, candidate)
        return dict(
            row,
            learned=len(reduced["rules"]),
            restored=metrics["effect_only"],
            diagnostics=dict(row["diagnostics"], **info, alignment=metrics),
        )

    def evaluate(policy, case):
        seed, ids = case
        return (
            control(seed)
            if policy == "reference"
            else trial(seed, tuple(ids), policy == "recover")
        )

    return evaluate


def experiment(args):
    """Freeze the evaluation partition separately from the reduced model."""
    frozen = repair_study.inputs(args, singles=args.singles)
    full = json.loads(args.model.read_bytes())
    full.pop("diagnostics", None)
    after = json.loads(args.evidence.read_bytes())["native"]["after"]
    tasks = operator_study.panel_tasks(frozen["story"], full, after)
    compiled = action_model.compile_model(args.story, args.solver)
    partition = groups(action_audit.predictions(compiled, full["rules"]), args.singles)
    cases = {
        f"{name}-s{seed}": [seed, ids]
        for name, ids in partition.items()
        for seed in tasks
    }
    run = evaluator(args, frozen["story"], full, tasks, compiled)
    return ablation.run_cases(args.out, frozen, cases, run)


def summary(out, result):
    """Report verified wins separately from structural matches."""

    def read(arm):
        return json.loads((out / arm / "evidence.json").read_bytes())["native"]["after"]

    dropped = read("drop")
    totals = defaultdict(Counter)
    for key, row in read("recover").items():
        name = key.split("-")[0]
        before = dropped[key]["solved"]
        totals[name].update(
            cases=1,
            drop_wins=before,
            wins=row["solved"],
            rescued=int(row["solved"] and not before),
            lost=int(before and not row["solved"]),
        )
        totals[name].update(row["diagnostics"]["alignment"])
    return {
        "study": result["study"],
        "decisions": {k: v["decision"] for k, v in result["arms"].items()},
        "groups": totals,
    }


def main(argv=None):
    """Record one release per private ledger."""
    parser = operator_study.panel_parser(__doc__)
    parser.add_argument(
        "--singles", action="store_true", help="include individual deletion controls"
    )
    args = parser.parse_args(argv)
    print(json.dumps(summary(args.out, experiment(args))))


if __name__ == "__main__":
    main()

"""Measure bulk replacement of grounded effects and guarded prompt outcomes."""

import json
from pathlib import Path

from tools import (
    ablation,
    action_audit,
    action_model,
    constraints,
    operator_study,
    repair_study,
    turns,
)


def _moves(rows):
    generated = {}
    for i, choices in rows.items():
        if write := action_audit.movement(choices):
            actor, _, dest = write["effect"]
            generated[i] = {
                "object": actor,
                "field": 4,
                "mask": 255,
                "before": write["guards"][0][2],
                "after": dest,
            }
    return generated


def variants(full, rows, initial):
    """Retain command slots and context. Erase travel payloads and inferred edges."""
    generated = _moves(rows)
    rules = [
        (
            dict(r, changes=[generated[r["id"]]], arrival=None, duration=1)
            if r["id"] in generated
            else r
        )
        for r in full["rules"]
    ]
    candidate = dict(full, rules=rules)
    reasons = constraints.infer(rules, initial)
    order = constraints.Reachability(constraints.graph(rules))
    skip = {edge for edge in reasons if edge[0] in generated}
    stripped = order.project(candidate, skip)
    dropped = dict(
        stripped,
        rules=[
            dict(r, changes=[]) if r["id"] in generated else r
            for r in stripped["rules"]
        ],
    )
    graph = constraints.graph(stripped["rules"])
    graph.add_edges_from(skip)
    return dropped, constraints.Reachability(graph).project(candidate), len(generated)


def intervene(model, rows, initial, classes):
    """Compose class replacements without conditioning on the reference deltas."""
    selected = {
        i: opts
        for i, (kind, opts) in turns.compile_outcomes(rows).items()
        if kind in classes
    }

    def replace(base, restore):
        rules = []
        for r in base["rules"]:
            if r["id"] in selected:
                outcomes = selected[r["id"]] if restore else []
                r = dict(r, changes=[], outcomes=outcomes, arrival=None, duration=1)
            rules.append(r)
        return dict(base, rules=rules)

    drop = replace(model, False)
    recover = replace(model, True)
    count = 0
    if "movement" in classes:
        drop, recover, count = variants(recover, rows, initial)
        drop = replace(drop, False)
    return drop, recover, count + len(selected)


def experiment(args):
    """Freeze panel budgets and compare verified schedules for each release."""
    frozen = repair_study.inputs(args, classes=sorted(set(args.classes)))
    game = frozen["story"]
    compiled = action_model.compile_model(args.story, args.solver)
    source = json.loads(args.zil.read_bytes())
    if source["story_sha256"] != game:
        raise ValueError("ZIL report story mismatch")
    full = json.loads(args.model.read_bytes())
    full.pop("diagnostics", None)
    rows = action_audit.predictions(compiled, full["rules"])
    evidence = json.loads(args.evidence.read_bytes())["native"]["after"]
    cases = {
        f"seed-{seed}": [seed, *task]
        for seed, task in operator_study.panel_tasks(game, full, evidence).items()
    }

    def evaluate(policy, case):
        seed, *task = case
        model = dict(full, seed=seed)
        count = 0
        if policy != "reference":
            dropped, recovered, count = intervene(
                model,
                rows,
                constraints.boot(args.solver, args.story, seed),
                args.classes,
            )
            model = dropped if policy == "drop" else recovered
        result = operator_study.score(args, game, model, task, policy)
        if policy == "reference" and (
            not result["solved"] or result["executed"] != task[1]
        ):
            raise ValueError("intact schedule failed to reproduce")
        result["learned"] -= count
        if policy == "recover":
            result["restored"] = count
        return result

    result = ablation.run_cases(args.out, frozen, cases, evaluate)
    reports = {}
    for key, (seed, *_) in cases.items():
        audit = action_audit.audit(
            args,
            full["rules"],
            rows,
            evidence[key]["commands"],
            seed,
        )
        audit["source"] = action_audit.source_diagnostics(source, rows)
        (args.out / f"{key}.json").write_text(json.dumps(audit), encoding="utf8")
        reports[key] = audit["counts"]
    return {
        "study": result["study"],
        "decisions": {k: v["decision"] for k, v in result["arms"].items()},
        "audit": reports,
    }


def main(argv=None):
    """Run one paired development ledger."""
    parser = operator_study.panel_parser(__doc__)
    parser.add_argument("zil", type=Path)
    parser.add_argument(
        "--classes",
        nargs="+",
        choices=["movement", "transfer", "toggle", "redirect"],
        default=["movement"],
    )
    print(json.dumps(experiment(parser.parse_args(argv))))


if __name__ == "__main__":
    main()

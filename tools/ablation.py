"""Paired Stoneburner development ledger for removing demonstrated operators."""

from importlib.metadata import version

from stoneburner import (
    Ledger,
    encode,
    exact_bundle,
    exact_plan,
    native_witnesses,
    pair_rows,
)
from tqdm import tqdm

METRICS = {
    "solved": "max",
    "length": "min",
    "executed": "min",
    "learned": "min",
    "edges": "min",
    "restored": "max",
}


def freeze(out, frozen, cases):
    """Treat all seeds of the same release as one sampling unit."""
    roles = {"learned": "diagnostic", "edges": "diagnostic", "restored": "diagnostic"}
    roles[frozen.get("target", "learned")] = "target"
    plan = exact_plan(
        cases,
        METRICS,
        roles=roles,
        paired={"length": "solved", "executed": "solved"},
        censored=True,
    )
    plan.update(
        project="invisisolver",
        scope="development",
        budget=2,
        units=[frozen["story"]],
        gates=["replay"],
        policies=["reference", "drop", "recover"],
        cases=cases,
    )
    plan["protocol"].update(inputs=frozen, pystoneburner=version("pystoneburner"))
    manifest = out / "plan.json"
    if out.exists():
        if manifest.read_bytes() != encode(plan):
            raise ValueError("changed ablation plan")
    else:
        out.mkdir(mode=0o700, parents=True)
        manifest.write_bytes(encode(plan))
    return plan


def measure(policy, cases, evaluate):
    """Check replay and operator counts before constructing exact pairs."""
    rows = {}
    for key, seed in tqdm(cases.items(), desc=policy, unit="seed"):
        row = evaluate(policy, seed)
        work = row["executed"]
        bad_work = bool(row["solved"]) if work is None else work < 0
        if (
            row["solved"] not in (0, 1)
            or row["length"] != (len(row["commands"]) if row["solved"] else None)
            or bad_work
            or any(row[k] < 0 for k in ("learned", "edges", "restored"))
        ):
            raise ValueError(f"inconsistent {policy} report for {key}")
        rows[key] = row
    return rows


def proposal(book):
    """Direct the recovery arm to every loss caused by removal."""
    if book is None:
        return {"arm": "drop", "source": "explore"}
    lost = book.history["drop"]["baseline"]["lost"]
    if not lost:
        return {"arm": "recover", "source": "explore"}
    return book.plan([("recover", "drop", "IR", lost)], remaining=1)["proposal"]


def run(out, frozen, seeds, evaluate):
    """Resume matching evidence, then compare removal and recovery to one control."""
    cases = {f"seed-{seed}": seed for seed in seeds}
    if not cases or len(cases) != len(seeds):
        raise ValueError("expected distinct seeds")
    plan = freeze(out, frozen, cases)

    def population(choice, witnesses):
        if witnesses["/native/proposal"] != choice:
            raise ValueError("changed intervention")
        return [
            [
                (name, frozen["story"], bool(pair["solved"][side]))
                for name, pair in witnesses["/measurements"].items()
            ]
            for side in (0, 1)
        ]

    with Ledger(out / "study.sqlite") as ledger:
        study = ledger.register(out / "plan.json", "reference")
        before = None
        while True:
            state = ledger.resume(study, gate="replay", population=population)
            if state.active:
                raise ValueError("ablation attempt already active")
            if not state.remaining:
                break
            if before is None:
                before = measure("reference", cases, evaluate)
            lease = ledger.ask(study, [proposal(state.book)], revision=state.revision)
            arm = lease["proposal"]["arm"]
            after = measure(arm, cases, evaluate)
            exact_bundle(
                out / arm,
                plan,
                "reference",
                arm,
                pair_rows(before, after, METRICS),
                [
                    {
                        "key": "replay",
                        "verdict": "pass",
                        "witnesses": ["/native/proposal", "/measurements"],
                    }
                ],
                {"before": before, "after": after, "proposal": lease["proposal"]},
                witnesses=native_witnesses(cases, METRICS),
            )
            ledger.ingest(out / arm, token=lease["token"])
        result = ledger.show(study)
        result["repairs"] = state.book.history if state.book else {}
        result["measurements"] = {
            arm: ledger.explain(study, arm, gate="replay")["witnesses"]["/measurements"]
            for arm in result["repairs"]
        }
        return result

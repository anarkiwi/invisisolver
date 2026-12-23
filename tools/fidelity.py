"""Measure predicted prompt changes on mainline and forked V3 commands."""

import argparse
from collections import Counter
import json
from pathlib import Path

from tqdm import tqdm

from tools import (
    action_audit,
    action_model,
    endings,
    fidelity_forks,
    invert,
    model,
    panel,
    repair_study,
    world,
)


def alternates(commands):
    """Repeat the previous action, substituting an observation for duplicates."""
    for previous, current in zip(["look", *commands], commands):
        yield (
            previous
            if previous != current
            else ("inventory" if current == "look" else "look")
        )


def changes(turn):
    """Project actual prompt deltas onto the action model's object vocabulary."""
    return set(action_audit.facts(panel.changes(turn)))


def forecast(events, state):
    """Predict deterministic object sites under the one-tick scheduling hypothesis."""
    for event in events:
        if event["random"]:
            continue
        current = state[f"global:{event['slot']}"]
        inside = state[f"parent:{event['actor']}"] == event["container"]
        if (
            inside == event["inside"]
            and (current + event["delta"]) % 65536 == event["trigger"]
        ):
            yield event["routine"], event["effect"]


def predictions(choices, state):
    """Preserve a separate set of candidate effects for each lexical parse."""
    for choice in choices:
        raw = set()
        gaps = set()
        for write in choice["writes"]:
            effect = tuple(write["effect"])
            if state.get(invert.field(*effect[:2])) == effect[-1]:
                continue
            raw.add(effect)
            gaps.update(write.get("skipped_guards", ()))
        yield raw, invert.active(choice["writes"], state), gaps


def confusion(counts, name, predicted, actual):
    """Accumulate set-based counts without scoring empty pairs as hits."""
    counts[name + "_tp"] += len(predicted & actual)
    counts[name + "_fp"] += len(predicted - actual)
    counts[name + "_fn"] += len(actual - predicted)


def dispatch_kind(callback, index):
    """Keep grammar dispatch separate from known scheduled callback roots."""
    if not callback:
        return "direct"
    if callback["table_word"] is None:
        return "indirect"
    return index.get(callback["routine"], "table")


def dispatch_index(schema):
    """Classify table routines without consulting a replay."""
    grammar = {form[k] for form in schema["forms"] for k in ("routine", "preaction")}
    registered = set(schema["registered"])
    return {
        **dict.fromkeys(grammar - registered, "grammar"),
        **dict.fromkeys(registered - grammar, "registered"),
    }


def origins(turn, missing, counts, dispatch):
    """Attribute omissions to the final observed write of each object field."""
    last = {(w["object"], w["field"]): w for w in turn["writes"]}
    for obj, slot, value in sorted(missing, key=str):
        write = last.get((obj, slot))
        if not write or write["after"] != value:
            counts["missing_untraced"] += 1
            continue
        callback = write["callback"]
        category = dispatch_kind(callback, dispatch)
        counts["missing_" + category] += 1
        yield write


def effects(counts, options, turn, dispatch):
    """Compare all enabled writes with the net changes visible at the next prompt."""
    actual = changes(turn)
    raw = set().union(*(r for r, _, _ in options))
    active = set().union(*(a for _, a, _ in options))
    counts["turns"] += 1
    counts["parsed"] += bool(options)
    counts["changed"] += bool(actual)
    counts["ambiguous"] += len(options) > 1
    counts["partial"] += any(g for _, _, g in options)
    counts["exact_changed"] += bool(actual) and active == actual
    counts["empty"] += not actual
    counts["empty_false_positive"] += not actual and bool(active)
    counts["parse_exact_changed"] += bool(actual) and any(
        a == actual for _, a, _ in options
    )
    confusion(counts, "object", active, actual)
    confusion(counts, "guard", active, raw & actual)
    counts["guard_tn"] += len(raw - active - actual)
    other = Counter(
        k.split(":")[0]
        for k, _, _ in model.deltas(turn)
        if not k.startswith(("attribute:", "parent:"))
    )
    counts.update({"unmodeled_" + k: v for k, v in other.items()})
    counts["full_changed"] += bool(actual or other)
    counts["full_exact_changed"] += bool(actual) and active == actual and not other
    return {
        "last_writes": list(origins(turn, actual - active, counts, dispatch)),
        "observed": sorted(actual, key=str),
        "predicted": sorted(active, key=str),
        "missing": sorted(actual - active, key=str),
        "spurious": sorted(active - actual, key=str),
        "rejected": sorted(raw - active, key=str),
        "other": other,
        "skipped": sorted(set().union(*(g for _, _, g in options))),
    }


def reverse(counts, index, state, choices, actual):
    """Compare an independent inverse query with an unambiguous lexical parse."""
    if not actual or len(choices) != 1 or choices[0]["actor"] is None:
        return None
    choice = choices[0]
    candidates = set(index.candidates(choice["actor"], state, actual))
    hit = invert.signature(choice) in candidates
    counts["inverse_queries"] += 1
    counts["inverse_hit"] += hit
    counts["inverse_unique"] += hit and len(candidates) == 1
    exact = set(index.exact(choice["actor"], state, candidates, actual))
    consistent = invert.signature(choice) in exact
    counts["inverse_exact"] += consistent
    counts["inverse_exact_unique"] += consistent and len(exact) == 1
    return {
        "candidates": sorted(candidates, key=str),
        "hit": hit,
        "exact": sorted(exact, key=str),
        "reference": invert.signature(choice),
    }


def _locations(compiled, state, command):
    actor = endings.PANEL.get(compiled[1]["story_sha256"], (None,))[0]
    actors = (
        (actor,) if actor is not None and "," not in command else compiled[0].actors
    )
    return {obj: state[f"parent:{obj}"] for obj in actors}


def evaluate(context, state, turn, counts):
    """Use supplied actor identities and their pre-turn locations only."""
    compiled, index, dispatch = context
    schema = compiled[1]
    choices = list(
        action_model.predict(
            compiled, turn["command"], _locations(compiled, state, turn["command"])
        )
    )
    predicted = set(forecast(schema["events"], state))
    observed = {
        (w["callback"]["routine"], w["pc"])
        for w in turn["writes"]
        if dispatch_kind(w["callback"], dispatch) == "registered"
    }
    confusion(counts, "event", predicted, observed)
    options = list(predictions(choices, state))
    result = effects(counts, options, turn, dispatch)
    result.update(
        command=turn["command"],
        alternatives=[
            {
                "binding": invert.signature(c),
                "actor": c["actor"],
                "facts": sorted(a, key=str),
            }
            for c, (_, a, _) in zip(choices, options, strict=True)
        ],
        deltas=list(model.deltas(turn)),
        inverse=reverse(counts, index, state, choices, set(result["observed"])),
        events=sorted(predicted),
        callbacks=sorted(observed),
    )
    return result


def run(args, compiled, index, seed, row):
    """Score both branches before advancing only the demonstration state."""
    commands = row["commands"]
    if not row["solved"] or len(commands) != row["length"]:
        raise ValueError("missing or incomplete panel win")
    line, forks = fidelity_forks.paired(
        args.solver, args.story, seed, commands, list(alternates(commands))
    )
    state = {
        k: v["initial"] for k, v in world.inventory(args.story.read_bytes()).items()
    }
    state.update({k: v for k, _, v in model.deltas(line[0])})
    context = compiled, index, dispatch_index(compiled[1])
    totals = {"main": Counter(), "fork": Counter()}
    rows = []
    for turn, fork in tqdm(
        zip(line[1:], forks, strict=True),
        total=len(commands),
        desc=f"seed {seed}",
        unit="turn",
    ):
        totals["fork"]["terminal"] += not fork["prompt"]
        rows.append(
            {
                "main": evaluate(context, state, turn, totals["main"]),
                "fork": evaluate(context, state, fork, totals["fork"]),
            }
        )
        state.update({k: v for k, _, v in model.deltas(turn)})
    return {"counts": totals, "turns": rows}


def main(argv=None):
    """Evaluate a frozen panel evidence file for each release seed."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    compiled = action_model.compile_model(args.story, args.solver)
    schema = compiled[1]
    index = invert.Inverse(schema)
    data = json.loads(args.evidence.read_bytes())["native"]["after"]
    seeds = repair_study.seeds(schema["story_sha256"])
    results = {s: run(args, compiled, index, s, data[f"seed-{s}"]) for s in seeds}
    print(json.dumps({"inputs": repair_study.inputs(args), "seeds": results}))


if __name__ == "__main__":
    main()

"""Compare composed IR prompt paths with a frozen transition fidelity report."""

import argparse
from dataclasses import replace
from collections import Counter
import json
from pathlib import Path

from tqdm import tqdm

from tools import (
    bindings,
    compose,
    dispatch,
    endings,
    fidelity,
    finite_plan,
    transition_memory,
    invert,
    model,
    panel,
    repair_study,
    world,
)


def facts(triples):
    """Normalize object effects to inventory names."""
    return {(invert.field(o, f), v) for o, f, v in triples}


def score(paths, reference, counts):
    """Compare complete alternatives, distinguishing prefix matches and unions."""
    expected = facts(reference["observed"])
    baseline = facts(reference["predicted"])
    goals = {(k, v) for k, _, v in reference["deltas"]}
    options = [
        {
            (k, v)
            for k, v in path["values"].items()
            if k.startswith(("parent:", "attribute:"))
        }
        for path in paths
    ]
    predicted = set().union(*options)
    events = {site for path in paths for site in path["events"]}
    complete = bool(paths) and all(p["gap"] is None for p in paths)
    agreed = complete and all(option == expected for option in options)
    counts["turns"] += 1
    counts["parsed"] += bool(paths)
    counts["complete"] += complete
    counts["changed"] += bool(expected)
    counts["baseline"] += bool(expected) and baseline == expected
    counts["exact"] += bool(expected) and agreed
    counts["rescued"] += bool(expected) and agreed and baseline != expected
    counts["lost"] += bool(expected) and not agreed and baseline == expected
    counts["empty_fp"] += not expected and bool(predicted)
    counts["possible"] += bool(expected) and any(
        option == expected and p["gap"] is None
        for option, p in zip(options, paths, strict=True)
    )
    counts["full_exact"] += (
        bool(goals)
        and complete
        and all(set(p["values"].items()) == goals for p in paths)
    )
    fidelity.confusion(counts, "object", predicted, expected)
    fidelity.confusion(counts, "event", events, set(map(tuple, reference["callbacks"])))
    for gap in {p["gap"] for p in paths if p["gap"]}:
        counts[f"gap:{gap}"] += 1
    return {
        "paths": paths,
        "exact": agreed,
        "baseline": baseline == expected,
        "missing": sorted(expected - predicted),
        "spurious": sorted(predicted - expected),
    }


def lexical_index(story, ir):
    """Allow a standalone adjective when it has no noun entry."""
    index = bindings.compile_index(story, ir)
    nouns = index.nouns.copy()
    for obj, words in index.adjectives.items():
        for word in words:
            if word not in index.nouns:
                nouns.setdefault(word, []).append(obj)
    return replace(index, nouns=nouns)


def local(prompt, actor, obj):
    """Test enclosing ancestry against the actor and active room."""
    anchors = {actor, prompt.read("global:0")}
    seen = set()
    while obj and obj not in seen:
        if obj in anchors:
            return True
        seen.add(obj)
        obj = prompt.read(f"parent:{obj}")
    return False


def verify(relation, prompt, rng, expected, predicted):
    """Regress the observed object delta and check the singleton closure."""
    target = transition_memory.Memory(prompt.data, prompt.fields)
    for key, value in expected:
        target.write(key, value)
    addresses = {prompt.fields[k]["address"] for k, _ in expected | predicted}
    state = transition_memory.entry(
        prompt.data, rng, addresses | relation.guards.keys() | relation.effects.keys()
    )
    domains = {k: frozenset([v]) for k, v in state.items()}
    goals = [(a, {target.data[a]}) for a in addresses]
    inverse = relation.preimage(goals, domains)
    if (inverse == frozenset()) != (expected == predicted):
        raise ValueError("joint object preimage disagrees with forward prediction")
    reached, enabled = finite_plan.closure(state, [relation])
    if enabled != [0] or any(
        values != {state[k], relation.effects.get(k, state[k])}
        for k, values in reached.items()
    ):
        raise ValueError("singleton closure disagrees with forward prediction")
    return inverse == frozenset()


def bindings_for(context, prompt, command):
    """Ground lexical alternatives using only the command and preceding prompt."""
    _, index, player = context
    choices = list(bindings.parse(index, command))
    for choice in choices:
        if choice["actor"] is None:
            choice["actor"] = player
    for role in ("direct", "indirect"):
        if len({c[role] for c in choices}) > 1:
            nearby = [c for c in choices if local(prompt, c["actor"], c[role])]
            if nearby:
                choices = nearby
    return choices


def predict(context, prompt, rng, row, counts):
    """Check each complete alternative independently before scoring the union."""
    program = context[0]
    choices = bindings_for(context, prompt, row["command"])
    paths = []
    expected = facts(row["observed"])
    for path, relation in program.branches(prompt.data, choices, rng):
        path["values"] = {
            k: v for k, v in path["values"].items() if prompt.read(k) != v
        }
        if relation is not None:
            predicted = {
                (k, v)
                for k, v in path["values"].items()
                if k.startswith(("parent:", "attribute:"))
            }
            counts["checked_paths"] += 1
            counts["inverse_matches"] += verify(
                relation, prompt, rng, expected, predicted
            )
        paths.append(path)
    return paths


def _replay(args, fields, seed, rows):
    commands = [r["main"]["command"] for r in rows]
    trace = panel.trace_report(
        args.solver, args.story, seed, commands, ["--prompt-bytes"]
    )
    memory = compose.transition_memory.Memory(args.story.read_bytes(), fields)
    return memory, trace


def audit(args, context, seed, rows):
    """Advance memory only after both predictions and verify mainline alignment."""
    memory, trace = _replay(args, context[0].fields, seed, rows)
    counts = {"main": Counter(), "fork": Counter()}
    turns = []
    for i, row in enumerate(tqdm(rows, desc=f"seed {seed}", unit="prompt")):
        before = trace["turns"][i]
        for at, value in before["bytes"]:
            memory.data[at] = value
        pair = {
            arm: score(
                predict(context, memory, before["rng"], row[arm], totals),
                row[arm],
                totals,
            )
            for arm, totals in counts.items()
        }
        if (
            list(map(list, model.deltas(trace["turns"][i + 1])))
            != row["main"]["deltas"]
        ):
            raise ValueError(f"mainline diverged on turn {i+1}")
        turns.append(pair)
    return {"counts": counts, "turns": turns}


def main(argv=None):
    """Lift each story once without tracing or oracle-derived routine addresses."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("reference", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    reference = json.loads(args.reference.read_bytes())
    if reference["inputs"]["story"] != repair_study.digest(args.story):
        raise ValueError("reference story mismatch")
    story = args.story.read_bytes()
    fields = world.inventory(story)
    ir, _ = dispatch.expand(
        args.solver, args.story, story, fields, ["--handlers", "--paths"]
    )
    context = (
        compose.Model(ir, fields, (args.solver, args.story, ir["story_sha256"])),
        lexical_index(args.story, ir),
        endings.PANEL.get(ir["story_sha256"], (None,))[0],
    )
    results = {
        s: audit(args, context, int(s), row["turns"])
        for s, row in reference["seeds"].items()
    }
    print(json.dumps({"inputs": repair_study.inputs(args), "seeds": results}))


if __name__ == "__main__":
    main()

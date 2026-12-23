"""Audit static object producers and enabled unions on frozen paired prompts."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from tqdm import tqdm

from tools import (
    action_audit,
    compose_audit,
    fidelity,
    finite_plan,
    model,
    panel,
    repair_study,
)


def matches(guards, state):
    """Require a known value even for negative tests."""
    return all(
        state.get(key) is not None and (state[key] in values) == positive
        for key, values, positive in guards
    )


class Index:
    """Index object facts independently of their potential grammar bindings."""

    def __init__(self, compiled):
        self.verbs = defaultdict(set)
        for form in compiled["forms"]:
            self.verbs[form["routine"]].add(form["action"])
            if any(t["template"] == "go <direct>" for t in form["templates"]):
                self.verbs[None].add(form["action"])
        rules = compiled["rules"]
        self.producers = finite_plan.producers(rules, range(len(rules)))
        self.reachable = finite_plan.producers(rules, compiled["enabled"]).keys()
        self.actions = defaultdict(list)
        self.unbound = 0
        for rule in rules:
            effects = {
                (k, v)
                for k, v in rule["effects"].items()
                if k.startswith(("attribute:", "parent:"))
            }
            if not effects:
                continue
            if not rule["actions"] and not any(
                positive and role in ("action", "direct", "indirect")
                for role, _, positive in rule["params"]
            ):
                self.unbound += 1
                continue
            for action in rule["actions"] or [None]:
                self.actions[action].append((rule, effects))

    def bindings(self, choices):
        """Preserve alternative action numbers sharing a grammar handler."""
        for choice in choices:
            routine, direct, indirect, direction = choice["binding"]
            for action in self.verbs[routine]:
                yield {
                    "action": action,
                    "actor": choice["actor"],
                    "direct": direction or direct or 0,
                    "indirect": indirect or 0,
                }

    def predict(self, roles, state):
        """Project guarded effects onto non-idempotent parent and attribute facts."""
        for key in (roles["action"], None):
            for rule, effects in self.actions[key]:
                if matches(rule["params"], roles) and matches(rule["guards"], state):
                    for k, v in effects:
                        if state[k] != v:
                            yield k, v


def structural(index, rules):
    """Measure fact availability, distinguishing independent and joint producers."""
    totals = Counter(unbound=index.unbound, rules=len(rules))
    for rule in rules:
        expected = compose_audit.facts(action_audit.facts(rule["changes"]))
        if rule["arrival"]:
            obj, destination = rule["arrival"]
            expected.add((f"parent:{obj}", destination))
        if expected:
            totals["with_effects"] += 1
            totals["effects"] += len(expected)
            totals["covered"] += len(expected & index.producers.keys())
            totals["reachable"] += len(expected & index.reachable)
            totals["all_covered"] += expected <= index.producers.keys()
            totals["single_producer"] += bool(
                set.intersection(*(index.producers.get(f, set()) for f in expected))
            )
    return totals


def score(index, state, row, counts):
    """Score all enabled command-linked writes against one observed net change."""
    choices = list(index.bindings(row["alternatives"]))
    predicted = {fact for roles in choices for fact in index.predict(roles, state)}
    expected = compose_audit.facts(row["observed"])
    counts["turns"] += 1
    counts["bound"] += bool(choices)
    counts["ambiguous"] += len(choices) > 1
    counts["changed"] += bool(expected)
    counts["exact"] += bool(expected) and predicted == expected
    counts["structural"] += len(expected & index.producers.keys())
    counts["reachable"] += len(expected & index.reachable)
    fidelity.confusion(counts, "object", predicted, expected)
    return {
        "missing": sorted(expected - predicted),
        "spurious": sorted(predicted - expected),
    }


def audit(index, state, rows, seed):
    """Advance from mainline deltas only after both arms have been scored."""
    totals = {"main": Counter(), "fork": Counter()}
    turns = []
    for row in tqdm(rows, desc=f"seed {seed}", unit="prompt"):
        turns.append(
            {
                arm: score(index, state, row[arm], counts)
                for arm, counts in totals.items()
            }
        )
        for key, before, after in row["main"]["deltas"]:
            if state.get(key) != before:
                raise ValueError(f"misaligned mainline at {len(turns)} for {key}")
            state[key] = after
    return {"counts": totals, "turns": turns}


def main(argv=None):
    """Evaluate the saved compiler output without consulting solution commands."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("story", "compiled", "reference", "hand"):
        parser.add_argument(name, type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    compiled, reference, hand = (
        json.loads(path.read_bytes())
        for path in (args.compiled, args.reference, args.hand)
    )
    data = args.story.read_bytes()
    if not (
        compiled["story_sha256"]
        == reference["inputs"]["story"]
        == repair_study.digest(args.story)
        and hand["story"] == list(data[2:4] + data[18:24] + data[28:30])
    ):
        raise ValueError("story mismatch")
    index = Index(compiled)
    seeds = {}
    for seed, row in reference["seeds"].items():
        boot = panel.replay_trace(args.solver, args.story, int(seed), [])[0]
        state = compiled["initial"].copy()
        state.update({key: value for key, _, value in model.deltas(boot)})
        seeds[seed] = audit(index, state, row["turns"], seed)
    print(
        json.dumps(
            {
                "inputs": repair_study.inputs(args),
                "hand": structural(index, hand["rules"]),
                "seeds": seeds,
            }
        )
    )


if __name__ == "__main__":
    main()

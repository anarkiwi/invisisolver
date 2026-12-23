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
    return finite_plan.satisfies(finite_plan.normalize(guards), state)


class Index:
    """Index object facts independently of their potential grammar bindings."""

    def __init__(self, compiled):
        self.verbs = defaultdict(set)
        for form in compiled["forms"]:
            self.verbs[form["routine"]].add(form["action"])
            if any(t["template"] == "go <direct>" for t in form["templates"]):
                self.verbs[None].add(form["action"])
        rules = list(map(finite_plan.Relation, compiled["rules"]))
        self.relations = rules
        self.domains = {k: frozenset(v) for k, v in compiled["domains"].items()}
        self.producers = finite_plan.producers(rules, range(len(rules)))
        self.reachable = finite_plan.producers(rules, compiled["enabled"]).keys()
        self.actions = defaultdict(list)
        self.unbound = 0
        for relation in rules:
            if not any(
                k.startswith(("attribute:", "parent:")) for k in relation.effects
            ):
                continue
            if not any(
                positive and role in ("action", "direct", "indirect")
                for role, _, positive in relation.params.values()
            ):
                self.unbound += 1
                continue
            _, actions, positive = relation.params.get("action", ("action", (), False))
            for action in sorted(actions) if positive else [None]:
                self.actions[action].append(relation)

    def supports(self, candidates, rule, expected):
        """Intersect hand entry facts with the preimage of one joint writer."""
        before = compose_audit.facts(action_audit.facts(rule["changes"], "before"))
        before.update((f"parent:{o}", v) for o, v in rule["locations"])
        if len(dict(before)) != len(before) or any(
            v not in self.domains[k] for k, v in before
        ):
            return False
        goals = [(k, {v}) for k, v in expected]
        for i in candidates:
            relation = self.relations[i]
            pre = relation.preimage(goals, self.domains)
            if pre is None:
                continue
            witness = {
                k: next(iter(self.domains[k]))
                for k in relation.guards.keys() | relation.deltas.keys()
            }
            witness.update((k, min(v)) for k, v in pre)
            witness.update(before)
            if relation.forward(witness) is not None:
                return True
        return False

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
            for relation in self.actions[key]:
                if effects := relation.forward(state, roles):
                    for k, v in effects.items():
                        if k.startswith(("attribute:", "parent:")) and state[k] != v:
                            yield k, v


def locations(index, rules, compiled):
    """Compare all distinct entry locations with parent domains and exit bindings."""
    required = {(o, v) for rule in rules for o, v in rule.get("locations", ())}
    missing = sorted(
        (o, v) for o, v in required if v not in index.domains[f"parent:{o}"]
    )
    actors = {
        actor
        for rule in compiled["rules"]
        if "exit" in rule
        for role, values, positive in rule["params"]
        if role == "actor" and positive
        for actor in values
    }
    return {
        "required": len(required),
        "covered": len(required) - len(missing),
        "missing": missing,
        "required_actors": sorted({o for o, _ in required}),
        "exit_actors": sorted(actors),
    }


def structural(index, rules, compiled):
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
            candidates = set.intersection(
                *(index.producers.get(f, set()) for f in expected)
            )
            totals["single_producer"] += bool(candidates)
            totals["outside_location"] += bool(candidates) and any(
                v not in index.domains[f"parent:{o}"] for o, v in rule["locations"]
            )
            totals["joint_enabled"] += bool(candidates) and index.supports(
                candidates, rule, expected
            )
    return {**totals, "location": locations(index, rules, compiled)}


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


def boot_hand(compiled, state, rules):
    """Isolate the effect of initialization without using any command deltas."""
    domains, enabled = finite_plan.closure(state, compiled["rules"])
    return structural(
        Index(dict(compiled, domains=domains, enabled=enabled)), rules, compiled
    )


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
        seeds[seed] = audit(index, state.copy(), row["turns"], seed)
        seeds[seed]["boot_hand"] = boot_hand(compiled, state, hand["rules"])
    print(
        json.dumps(
            {
                "inputs": repair_study.inputs(args),
                "hand": structural(index, hand["rules"], compiled),
                "seeds": seeds,
            }
        )
    )


if __name__ == "__main__":
    main()

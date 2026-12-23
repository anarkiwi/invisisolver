"""Bind static finite rules to lexical commands for native VM search."""

import argparse
from collections import defaultdict
from itertools import product
import json
from pathlib import Path
import subprocess

from tqdm import tqdm

from tools import bindings, finite_plan, model, world

ROLES = ("direct", "indirect")
UNARY = {"get", "take", "open", "close", "drop", "enter", "wear", "push", "turn"}
META = {
    "save",
    "restor",
    "restar",
    "script",
    "unscri",
    "q",
    "quit",
    "brief",
    "verbose",
    "verbos",
    "super",
    "g",
}


def phrases(index):
    """Prefer unique dictionary nouns, then qualified noun phrases."""
    options = defaultdict(list)
    for noun, objects in index.nouns.items():
        for obj in objects:
            options[obj].append((len(objects), noun))
            for adj in index.adjectives.get(obj, ()):
                count = sum(adj in index.adjectives.get(i, ()) for i in objects)
                options[obj].append((count, adj + " " + noun))
    return {
        i: min(rows, key=lambda r: (r[0], len(r[1]), r[1]))[1]
        for i, rows in options.items()
    }


def allowed(params, key, options):
    """Intersect grounded parameter assignments with a finite vocabulary."""
    if key not in params:
        return options
    return sorted(finite_plan.intersect(frozenset(options), params[key]))


def positive(params, key):
    """Return literal equality alternatives when a parameter is constrained."""
    if key in params and params[key][2]:
        return sorted(params[key][1])
    return []


class Vocabulary:
    """Share template choices and the static actor set between rule instances."""

    def __init__(self, index, report):
        self.names = phrases(index)
        self.numbers = set(index.nouns.get(report.get("number_token"), ()))
        self.actors = sorted(
            {
                v
                for r in report["rules"]
                if "exit" in r
                for key, vs, t in r["params"]
                if key == "actor" and t
                for v in vs
            }
        )
        self.directions = {
            v: k for k, v in sorted(index.directions.items(), reverse=True)
        }
        self.templates = defaultdict(list)
        for form in report["forms"]:
            choices = [
                t["template"]
                for t in form["templates"]
                if t["template"]
                and t["template"].split()[0] not in META
                and not t["template"].startswith(("#", "$"))
            ]
            if choices:
                self.templates[form["action"]].append(
                    (form["arity"], min(choices, key=lambda t: len(t.split())))
                )

    def prefix(self, actor):
        """Address remote actors explicitly when the grammar has multiple actors."""
        if actor is None or len(self.actors) == 1:
            return ""
        return self.names[actor] + ", "

    def render(self, template, values, params):
        """Use numeric literals in place of the parser's number object."""
        for number in (
            positive(params, "number") if self.numbers.intersection(values) else [None]
        ):
            text = template
            for name, obj in zip(ROLES, values):
                text = text.replace(
                    "<" + name + ">",
                    str(number) if obj in self.numbers else self.names[obj],
                )
            yield text, tuple(v for v in values if v not in self.numbers)

    def instances(self, params, action):
        """Ground unary forms and binary forms with constrained noun arguments."""
        for arity, template in self.templates[action]:
            if any(not allowed(params, key, [0]) for key in ROLES[arity:]):
                continue
            if arity == 2 and not all(positive(params, k) for k in ROLES):
                continue
            if (
                arity
                and not positive(params, "direct")
                and template.split()[0] not in UNARY
            ):
                continue
            for values in product(
                *(allowed(params, k, self.names) for k in ROLES[:arity])
            ):
                yield from self.render(template, values, params)

    def commands(self, rule):
        """Key each command by spelling, actor and concrete scope requirements."""
        relation = finite_plan.Relation(rule)
        params = relation.params
        if not relation.accepts():
            return
        actors = (
            allowed(params, "actor", self.actors)
            if "actor" in params or len(self.actors) == 1
            else [None]
        )
        for actor in actors:
            if actor is not None and len(self.actors) > 1 and actor not in self.names:
                continue
            prefix = self.prefix(actor)
            if "exit" in rule:
                for direction in allowed(params, "direct", self.directions):
                    yield prefix + self.directions[direction], actor, ()
            for action in positive(params, "action") if "exit" not in rule else []:
                for text, objects in self.instances(params, action):
                    yield prefix + text, actor, objects

    def fallback(self):
        """Permit movement, time passage and basic unary probes without a producer."""
        actor = self.actors[0] if len(self.actors) == 1 else None
        for text in ["wait", *self.directions.values()]:
            yield text, actor, ()
        for action, forms in self.templates.items():
            for arity, template in forms:
                if arity == 0:
                    yield template, actor, ()
            for text, objects in self.instances({}, action):
                yield text, actor, objects


def export(story, compiled, solver):
    """Project a story-bound model without plan results or replay evidence."""
    ir = json.loads(subprocess.check_output([solver, story, "--ir", "--handlers"]))
    if ir["story_sha256"] != compiled["story_sha256"]:
        raise ValueError("finite IR story mismatch")
    vocab = Vocabulary(bindings.compile_index(story, ir), compiled)
    data = story.read_bytes()
    fields = world.inventory(data)
    commands = defaultdict(set)
    access = {}
    for i, rule in enumerate(tqdm(compiled["rules"], desc="ground", unit="rule")):
        for key in (
            *rule["effects"],
            *rule.get("deltas", {}),
            *(g[0] for g in rule["guards"]),
        ):
            access[key] = {}
        for cmd in vocab.commands(rule):
            commands[cmd].add(i)
    model.materialize(fields, access, data)
    for cmd in vocab.fallback():
        commands.setdefault(cmd, set())
    return {k: compiled[k] for k in ("story_sha256", "rules", "enabled", "goal")} | {
        "pc": compiled["victory"]["pc"],
        "fields": fields,
        "commands": [
            {"text": text, "actor": actor, "objects": objects, "rules": sorted(ids)}
            for (text, actor, objects), ids in commands.items()
        ],
    }


def main(argv=None):
    """Export the private native search input."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("compiled", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    print(
        json.dumps(
            export(args.story, json.loads(args.compiled.read_bytes()), args.solver)
        )
    )


if __name__ == "__main__":
    main()

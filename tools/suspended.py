"""Hand-pruned Suspended release 8 experiment with a learned repair scheduler."""

import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import z3

from tools.model import deltas
from tools.relations import check, required
from tools.symbolic import Compiler, ENTRY, word
from tools.world import inventory

DIGEST = "e499cef6be2af274937591bf05ba275f4b383fb35ee8f0e1e9f47b940275d655"
CIRCLE = 54412
END_GAME = 54670


def prune(model):
    """Remove all circle and terminal operators, preserving physical dependencies."""
    rules = [
        r for r in model["rules"] if not r["goal"] and "circle" not in r["cmd"].lower()
    ]
    ids = {r["id"]: i for i, r in enumerate(rules)}
    return {
        **model,
        "goal": "physical repairs",
        "rules": [
            dict(r, id=ids[r["id"]], requires=[ids[p] for p in r["requires"]])
            for r in rules
        ],
    }


def requirements(compiler):
    """Intersect necessary conditions for the two possible code flag writes."""
    memory = compiler.memory
    keys = ["parent:10", "global:174", "global:175", "global:129"]
    post = z3.Or(*(compiler.summary(CIRCLE, 0, pc).live for pc in (54478, 54488)))
    solver = z3.Solver()
    status, witness = check(solver, post)
    if status != z3.sat:
        raise ValueError("unreachable code writes")
    values = {
        k: witness.eval(memory.read(ENTRY, k), model_completion=True).as_long()
        for k in keys
    }
    necessary = required(solver, post, memory, values)
    if necessary.keys() != values.keys():
        raise ValueError("incomplete repair guards")
    return necessary


def goal(names, guards, rules):
    """Project wire installations onto the displaced cables held by robots."""
    pairs = [(10, guards["parent:10"]), (52, 146)]
    for slot in (174, 175):
        wire = guards[f"global:{slot}"]
        (exchange,) = [
            r
            for r in rules
            if any(
                e["field"] == 4 and e["object"] == wire and e["after"] in (45, 50)
                for e in r["changes"]
            )
        ]
        (install,) = [e for e in exchange["changes"] if e["object"] == wire]
        (old,) = [
            e
            for e in exchange["changes"]
            if e["field"] == 4
            and e["before"] == install["after"]
            and e["after"] == install["before"]
        ]
        pairs.append((old["object"], old["after"]))
    return "in=" + ";".join(f"{names[str(a)]}:{names[str(b)]}" for a, b in pairs)


def prompt(memory, story, turns):
    """Project the repaired prompt onto fields read by the circle handler."""
    values = {k: f["initial"] for k, f in memory.fields.items()}
    for turn in turns:
        values.update((k, v) for k, _, v in deltas(turn))
    base = values["global:152"]
    table = story[base + 2 : base + 18]
    buttons = [int.from_bytes(table[i : i + 2], "big") for i in range(0, 16, 2)]
    state = z3.K(z3.BitVecSort(16), z3.BitVecVal(0, 8))
    for i, b in enumerate(table):
        state = z3.Store(state, base + 2 + i, b)
    for slot in (150, 151, 152, 153, 154, 174, 175):
        state, _ = memory.store(
            state, {"store_global": slot}, [word(values[f"global:{slot}"])]
        )
    state, _ = memory.store(state, "move", [word(10), word(values["parent:10"])])
    for obj in buttons:
        if values[f"attribute:{obj}:12"]:
            state, _ = memory.store(state, "set_attribute", [word(obj), word(12)])
    return state, buttons


def reset(compiler, story, turns, verb):
    """Compose the single-selection return and the branch into END-GAME."""
    memory = compiler.memory
    state, buttons = prompt(memory, story, turns)
    state, _ = memory.store(state, {"store_global": 129}, [word(verb)])
    solver = z3.Solver()
    choices = z3.BitVecs("first second", 16)
    for choice, site in zip(choices, (54585, END_GAME)):
        solver.add(z3.Or(*(choice == b for b in buttons)))
        state, _ = memory.store(state, {"store_global": 127}, [choice])
        result = compiler.summary(CIRCLE, 0, site).bind(
            state, [], compiler.functions[str(CIRCLE)]["defaults"]
        )
        solver.add(z3.simplify(result.live))
        state = z3.simplify(result.memory)
    if solver.check() != z3.sat:
        raise ValueError("no proven two-press win")
    return [solver.model().eval(c).as_long() for c in choices]


def lift(solver, story):
    """Restrict the symbolic model to CIRCLE-FCN up to its terminal call."""
    ir = json.loads(
        subprocess.check_output([solver, story, "--ir", f"--routine={CIRCLE:x}"])
    )
    if ir["story_sha256"] != DIGEST:
        raise ValueError("expected Suspended release 8")
    fn = ir["functions"][str(CIRCLE)]
    fn["effects"] = [e for e in fn["effects"] if e["pc"] != END_GAME]
    return ir["objects"], Compiler(
        {"fields": inventory(story.read_bytes()), "functions": {str(CIRCLE): fn}},
        unroll=8,
    )


def schedule_repairs(solver, story, model, seed, spec):
    """Rebind the physical operators and replay the resulting schedule."""
    with TemporaryDirectory(dir=story.parent) as folder:
        rules = Path(folder) / "rules.json"
        rules.write_text(json.dumps(dict(model, seed=seed)), encoding="utf8")
        schedule = json.loads(
            subprocess.check_output(
                [solver, story, "--regress", spec, rules, str(seed)]
            )
        )
        commands = schedule["commands"]
        prefix = Path(folder) / "prefix"
        prefix.write_text("\n".join(commands) + "\n", encoding="utf8")
        replay = json.loads(
            subprocess.check_output(
                [solver, story, "--ir", f"--trace={prefix}", f"--seed={seed}"]
            )
        )
    turns = replay["trace"]["turns"]
    if len(turns) != len(commands) + 1:
        raise ValueError("incomplete repair replay")
    return schedule, turns


def plan(solver, story, model, seed):
    """Schedule repairs in a new VM and bind the slice to that prompt."""
    if prune(model) != model:
        raise ValueError("expected pruned rules")
    names, compiler = lift(solver, story)
    guards = requirements(compiler)
    spec = goal(names, guards, model["rules"])
    schedule, turns = schedule_repairs(solver, story, model, seed, spec)
    buttons = reset(compiler, story.read_bytes(), turns, guards["global:129"])
    suffix = [f"iris,press {names[str(b)].lower()} circle" for b in buttons]
    return {
        "training_seed": model["seed"],
        "seed": seed,
        "guards": guards,
        "goal": spec,
        "trials": schedule["trials"],
        "commands": schedule["commands"] + suffix,
    }


def main(argv=None):
    """Export a stripped model or solve from that export."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--prune", action="store_true")
    mode.add_argument("--seed", type=int)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--story", type=Path, default=Path("target/suspended.z3"))
    args = parser.parse_args(argv)
    model = json.loads(args.model.read_text(encoding="utf8"))
    print(
        json.dumps(
            prune(model)
            if args.prune
            else plan(args.solver, args.story, model, args.seed)
        )
    )


if __name__ == "__main__":
    main()

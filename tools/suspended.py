"""Hand-pruned Suspended release 8 experiment with a learned repair scheduler."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
from struct import unpack_from
import subprocess
from tempfile import TemporaryDirectory

import z3

from tools import transitions
from tools.model import deltas
from tools.panel import replay_trace
from tools.relations import check, required
from tools.symbolic import Compiler, ENTRY, word
from tools.world import inventory

DIGEST = "e499cef6be2af274937591bf05ba275f4b383fb35ee8f0e1e9f47b940275d655"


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


@dataclass(frozen=True)
class Selectors:
    """The counted button list and its common handler."""

    table: str
    buttons: tuple
    root: int


def panels(story, fields):
    """Identify counted tables of distinct selectors sharing a V3 action property."""
    for key, field in fields.items():
        address = field["initial"]
        if not key.startswith("global:") or address + 2 > len(story):
            continue
        (count,) = unpack_from(">H", story, address)
        if not 1 < count <= 255 or address + 2 * (count + 1) > len(story):
            continue
        buttons = unpack_from(f">{count}H", story, address + 2)
        if len(set(buttons)) != count:
            continue
        handlers = {fields.get(f"property:{b}:11", {}).get("initial") for b in buttons}
        if len(handlers) == 1 and None not in handlers:
            yield Selectors(key, buttons, handlers.pop() * 2)


def handler_sites(fn):
    """Find the tail call protected by local flag writes and the one-press return."""
    results = {
        edge["return"]["result"]
        for edge in fn["exits"].values()
        if "result" in edge.get("return", {})
    }
    (end,) = (e for e in fn["effects"] if e["op"] == "call" and e["pc"] in results)
    reads = transitions.transition(fn, end)["requires"]
    writes = [
        transitions.transition(fn, e)
        for e in fn["effects"]
        if transitions.location(e) in reads and isinstance(e["op"], dict)
    ]
    outputs = {e["pc"] for e in fn["effects"] if e["op"] == "output"}
    (first,) = (
        pcs[0]
        for label, pcs in fn["blocks"].items()
        if len(pcs) == 1
        and pcs[0] in outputs
        and fn["exits"][label].get("return") == {"word": 1}
        and any(
            truth and test["op"] == "eq_any" and test["args"][1:] == [{"word": 1}]
            for pc, truth in fn["guards"][label]
            for test in [fn["defs"][str(fn["tests"][str(pc)]["value"]["ref"])]]
        )
    )
    return (first, end["pc"]), writes, end["args"][0]["word"] * 2


class Panel(Compiler):
    """Bind reset selectors, storage fields and terminal sites from one handler."""

    def __init__(self, fields, table, fn):
        self.controls = table
        self.sites, self.writes, self.ending = handler_sites(fn)
        (press,) = (e for e in fn["effects"] if e["op"] == "set_attribute")
        self.direct, self.bit = (
            press["args"][0]["global"]["slot"],
            press["args"][1]["word"],
        )
        self.inputs = {
            key
            for e in [*self.writes, transitions.transition(fn, press)]
            for key in e["requires"]
            if key in fields
        }
        self.inputs.update(w["target"] for w in self.writes)
        self.inputs.add(table.table)
        fn = dict(fn, effects=[e for e in fn["effects"] if e["pc"] != self.sites[-1]])
        super().__init__(
            {"fields": fields, "functions": {str(self.controls.root): fn}},
            unroll=len(self.controls.buttons),
        )

    @property
    def action(self):
        """The verb is the sole literal global required before selecting a button."""
        fn = self.functions[str(self.controls.root)]
        (press,) = (e for e in fn["effects"] if e["op"] == "set_attribute")
        (verb,) = (
            k
            for k in transitions.transition(fn, press)["requires"]
            if k.startswith("global:") and k != f"global:{self.direct}"
        )
        return verb


def requirements(compiler):
    """Prove which entry values are fixed for every acceptable flag write."""
    memory = compiler.memory
    post = z3.Or(
        *(
            compiler.summary(compiler.controls.root, 0, w["pc"]).live
            for w in compiler.writes
        )
    )
    solver = z3.Solver()
    status, witness = check(solver, post)
    if status != z3.sat:
        raise ValueError("unreachable code writes")
    values = {
        k: witness.eval(memory.read(ENTRY, k), model_completion=True).as_long()
        for k in sorted(compiler.inputs)
    }
    necessary = required(solver, post, memory, values)
    if compiler.action not in necessary:
        raise ValueError("missing selector action")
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


def prompt(compiler, story, turns):
    """Project the repaired prompt onto fields read by the circle handler."""
    memory = compiler.memory
    values = {k: f["initial"] for k, f in memory.fields.items()}
    for turn in turns:
        values.update((k, v) for k, _, v in deltas(turn))
    base = values[compiler.controls.table] + 2
    state = z3.K(z3.BitVecSort(16), z3.BitVecVal(0, 8))
    for i, b in enumerate(story[base : base + 2 * len(compiler.controls.buttons)]):
        state = z3.Store(state, base + i, b)
    for key in sorted(compiler.inputs):
        field, index = key.split(":")
        if field == "global":
            state, _ = memory.store(
                state, {"store_global": int(index)}, [word(values[key])]
            )
        elif field == "parent":
            state, _ = memory.store(
                state, "move", [word(int(index)), word(values[key])]
            )
    for obj in compiler.controls.buttons:
        if values[f"attribute:{obj}:{compiler.bit}"]:
            state, _ = memory.store(
                state, "set_attribute", [word(obj), word(compiler.bit)]
            )
    return state


def reset(compiler, story, turns, verb):
    """Compose the single-selection return and the branch into END-GAME."""
    memory = compiler.memory
    state = prompt(compiler, story, turns)
    key = compiler.action
    state, _ = memory.store(
        state, {"store_global": int(key.split(":")[1])}, [word(verb)]
    )
    solver = z3.Solver()
    choices = z3.BitVecs("first second", 16)
    for choice, site in zip(choices, compiler.sites, strict=True):
        solver.add(z3.Or(*(choice == b for b in compiler.controls.buttons)))
        state, _ = memory.store(state, {"store_global": compiler.direct}, [choice])
        result = compiler.summary(compiler.controls.root, 0, site).bind(
            state, [], compiler.functions[str(compiler.controls.root)]["defaults"]
        )
        solver.add(z3.simplify(result.live))
        state = z3.simplify(result.memory)
    if solver.check() != z3.sat:
        raise ValueError("no proven two-press win")
    return [solver.model().eval(c).as_long() for c in choices]


def lift(solver, story):
    """Resolve the control handler from the shared selector table."""
    data = story.read_bytes()
    fields = inventory(data)
    (table,) = panels(data, fields)
    ir = json.loads(
        subprocess.check_output([solver, story, "--ir", f"--routine={table.root:x}"])
    )
    if ir["story_sha256"] != DIGEST:
        raise ValueError("expected Suspended release 8")
    return ir["objects"], Panel(fields, table, ir["functions"][str(table.root)])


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
    return schedule, replay_trace(solver, story, seed, commands)


def plan(solver, story, model, seed):
    """Schedule repairs in a new VM and bind the slice to that prompt."""
    if prune(model) != model:
        raise ValueError("expected pruned rules")
    names, compiler = lift(solver, story)
    guards = requirements(compiler)
    spec = goal(names, guards, model["rules"])
    schedule, turns = schedule_repairs(solver, story, model, seed, spec)
    buttons = reset(compiler, story.read_bytes(), turns, guards[compiler.action])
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

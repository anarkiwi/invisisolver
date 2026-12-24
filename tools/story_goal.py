"""Locate a labelled ending in lifted V3 code and bind its room event."""

import json
import subprocess

import z3

from tools import finite_grammar, plan_study, symbolic, victory_slice


def decode(story, solver, roots, marker):
    """Decode inline and constant-address strings through the native disassembler."""
    result = subprocess.check_output(
        [
            solver,
            story,
            "--disasm",
            "--json",
            *(f"--routine={root:x}" for root in roots),
        ]
    )
    for row in json.loads(result)["instructions"]:
        if marker in (row["string"] or ""):
            yield row["routine"], row["pc"]


def output(story, solver, ir, marker):
    """Match decoded strings only at output instructions in the lifted program."""
    sites = {
        (int(root), e["pc"])
        for root, fn in ir["functions"].items()
        for e in fn["effects"]
        if e["op"] == "output"
    }
    if not sites or not marker:
        raise ValueError("missing output sites or marker")
    roots = sorted({root for root, _ in sites})
    matches = set(decode(story, solver, roots, marker)) & sites
    if len(matches) != 1:
        raise ValueError(("expected one ending output", len(matches)))
    return matches.pop()


def discover(story, solver, ir, roots, game):
    """Recover the owning room and local constraints at the requested output."""
    owner, pc = output(story, solver, ir, plan_study.ENDINGS[game][0])
    (room,) = {int(k.split(":")[1]) for k in roots[owner] if k.startswith("property:")}
    fn = ir["functions"][str(owner)]
    tests = [victory_slice.predicate(fn, b, t) for b, t in fn["guards"][str(pc)]]
    (event,) = {
        values[0]
        for k, values, include in tests
        if k == "input:0" and include and len(values) == 1
    }
    goal = {"room": room, "routine": owner, "pc": pc, "event": event, "guards": tests}
    if any(key == "input:0" and (event in vs) != include for key, vs, include in tests):
        raise ValueError("inconsistent ending event")
    return goal


def directions(ir, index, goal):
    """Prove which parser directions suffice for the room to print its ending."""
    compiler = symbolic.Compiler({"fields": index.fields, "functions": ir["functions"]})
    summary = compiler.summary(goal["routine"], 0, goal["pc"])
    live = z3.And(summary.live, z3.Not(summary.gap))
    if compiler.unsupported:
        raise ValueError("unsupported ending handler")
    roles = {
        role: compiler.memory.read(symbolic.ENTRY, k) for k, role in index.roles.items()
    }
    solver = z3.Solver()
    solver.add(symbolic.PARAMS[0] == goal["event"])
    for form in finite_grammar.motion_forms(ir):
        walk = roles["action"] == form["action"]
        for code, names in ir["grammar"]["directions"].items():
            direction = roles["direct"] == int(code)
            if (
                solver.check(walk, direction) == z3.sat
                and solver.check(walk, direction, z3.Not(live)) == z3.unsat
            ):
                yield names[0]

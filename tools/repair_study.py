"""Compare hand-selected IR recoveries against demonstration-dependent models."""

import argparse
from functools import cache
import hashlib
import json
from pathlib import Path
import subprocess

import networkx as nx

from tools import ablation, constraints, exchange, suspended, panel
from tools.endings import PANEL


def digest(path):
    """Identify study inputs by content."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs(args, **settings):
    """Bind file inputs and analysis code to the ledger before any preparation."""
    frozen = {
        k: digest(v)
        for k, v in vars(args).items()
        if k != "out" and isinstance(v, Path)
    }
    frozen["sources"] = {
        p.name: digest(p)
        for p in Path(__file__).parent.glob("*.py")
        if not p.name.startswith("test_")
    }
    return dict(frozen, **settings)


def seeds(game):
    """Group repeated runs of a release in one study."""
    return [1, 2, 3, 42] if game == suspended.DIGEST else [1]


def markers(game):
    """Require both the terminal message and the release-specific score or rank."""
    if game == suspended.DIGEST:
        return ("You successfully completed your task", "your ranking was 1.")
    return PANEL[game][1:]


def replay(vm, story, seed, commands, required):
    """Check completion and rank in an independent interpreter."""
    result = subprocess.run(
        [vm, "-m", "-p", "-s", str(seed), story],
        input="\n".join(commands) + "\n",
        text=True,
        capture_output=True,
        check=True,
    )
    return all(m in result.stdout for m in required), result.stdout[-700:]


def evaluate(args, arms, policy, seed):
    """Score a fresh schedule, or diagnose a missing producer before search."""
    model, evidence, missing = arms[policy]
    learned = model["rules"][: len(model["rules"]) - len(evidence)]
    diagnostics = {"missing": missing, "operators": evidence}
    row = {
        "learned": len(learned),
        "edges": sum(len(r["requires"]) for r in learned),
        "restored": len(evidence),
        "executed": 0,
        "commands": [],
        "solved": 0,
        "length": None,
        "diagnostics": diagnostics,
    }
    if missing:
        return row
    if seed == 1:
        export(args.out, policy, model)
    result = suspended.plan(args.solver, args.story, model, seed)
    commands = result.pop("commands")
    won, ending = replay(args.vm, args.story, seed, commands, markers(suspended.DIGEST))
    diagnostics.update(result, ending=ending)
    row.update(
        commands=commands,
        executed=result["trials"],
        solved=int(won),
        length=len(commands) if won else None,
    )
    return row


def prepare(args):
    """Withhold the two exchanges and relift from the pruned action set."""
    baseline = json.loads(args.model.read_text(encoding="utf8"))
    if suspended.prune(baseline) != baseline:
        raise ValueError("expected a reset-free reference")
    names, compiler = suspended.lift(args.solver, args.story)
    guards = suspended.requirements(compiler)
    reduced = exchange.drop(baseline, guards)
    recovered, sites = exchange.recover(
        args.solver, args.story, compiler.memory.fields, guards, reduced
    )
    if args.joint:
        recovered = exchange.joint_inputs(recovered, sites)
        sites = [
            dict(site, rule=recovered["rules"][site["rule"]["id"]]) for site in sites
        ]
    goal = suspended.goal(names, guards, baseline["rules"])
    if suspended.goal(names, guards, recovered["rules"]) != goal:
        raise ValueError("changed evaluation target")
    missing = [
        part
        for part in goal[3:].split(";")
        if not any(
            e["field"] == 4
            and names[str(e["object"])] + ":" + names[str(e["after"])] == part
            for r in reduced["rules"]
            for e in r["changes"]
            if e["after"]
        )
    ]
    return {
        "reference": (baseline, [], []),
        "drop": (reduced, [], missing),
        "recover": (recovered, sites, []),
    }


def export(out, policy, model):
    """Persist the exact operator input for independent scheduling studies."""
    path = out / f"{policy}.rules"
    path.write_text(json.dumps(model), encoding="utf8")
    return path


def single_player(args, models, policy, seed):
    """Count each retained timed leg once before expanding its intermediate moves."""
    model = models[policy]
    rules = model["rules"]
    graph = constraints.graph(rules)
    info = model["diagnostics"]
    synthesized = (
        info["prefix"]
        - info["waypoints_and_actions"]
        + (len(info["ending"]) if policy == "recover" else 0)
    )
    row = {
        "learned": len(rules) - synthesized,
        "edges": sum(len(r["requires"]) for r in rules) - synthesized,
        "restored": synthesized if policy == "recover" else 0,
        "commands": [],
        "length": None,
        "executed": 0,
        "solved": 0,
        "diagnostics": dict(info, critical_path=nx.dag_longest_path_length(graph) + 1),
    }
    if not any(r["goal"] for r in rules):
        row["diagnostics"]["missing"] = "terminal operator"
        return row
    path = export(args.out, policy, model)
    plan = panel.solve(args.solver, args.story, path)
    commands = plan["commands"]
    won, ending = replay(
        args.vm, args.story, seed, commands, markers(digest(args.story))
    )
    row["diagnostics"].update(transcript_tail=ending)
    return dict(
        row,
        commands=commands,
        solved=int(won),
        length=len(commands) if won else None,
        executed=plan["trials"],
    )


def endings(args):
    """Train only on a prefix, reserving the remaining inputs for the control."""
    ir = panel.lift(args.solver, args.story, args.model)
    data = args.story.read_bytes()
    control = args.control.read_text(encoding="utf8").splitlines()
    prefix = args.model.read_text(encoding="utf8").splitlines()
    dropped = panel.compile_model(ir, data, [])
    if (
        len(prefix) != dropped["diagnostics"]["prefix"]
        or control[: len(prefix)] != prefix
        or len(control) <= len(prefix)
    ):
        raise ValueError("expected a strict prefix ending at the IR boundary")
    return {
        "reference": panel.compile_model(ir, data, control[len(prefix) :]),
        "drop": dropped,
        "recover": panel.compile_model(ir, data),
    }


def main(argv=None):
    """Run or resume the seed panel with identical frozen inputs."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    for name, path in {
        "solver": "target/release/invisisolver",
        "story": "target/suspended.z3",
        "model": "target/oracle/physical.json",
        "vm": "/usr/games/dfrotz",
    }.items():
        parser.add_argument("--" + name, type=Path, default=Path(path))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--joint", action="store_true")
    mode.add_argument("--control", type=Path)
    args = parser.parse_args(argv)
    frozen = inputs(args, joint=args.joint)
    prepare_models, score = (
        (endings, single_player) if args.control else (prepare, evaluate)
    )

    @cache
    def models():
        return prepare_models(args)

    def runner(policy, seed):
        return score(args, models(), policy, seed)

    print(json.dumps(ablation.run(args.out, frozen, seeds(frozen["story"]), runner)))


if __name__ == "__main__":
    main()

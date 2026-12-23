"""Regress joint field goals through bounded choices of lifted V3 routines."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import z3
from tqdm import tqdm
from tools.symbolic import Compiler, ENTRY, Summary, word


def number(n, maximum=65535):
    """Require nonnegative bounds and unsigned V3 words."""
    if isinstance(n, bool) or not isinstance(n, int) or not 0 <= n <= maximum:
        raise ValueError(f"expected integer in 0..{maximum}, got {n!r}")
    return n


def field(memory, key):
    """Only expose scalar fields with modeled semantics."""
    info = memory.fields[key]
    if info["width"] > 2 or key.startswith(("child:", "sibling:")):
        raise ValueError(f"unsupported scalar field {key}")
    return memory.read(ENTRY, key)


def facts(memory, values):
    """Build simultaneous field equalities over a shared byte array."""
    return z3.And(
        *[
            field(memory, k) == number(v, memory.fields[k]["max"])
            for k, v in values.items()
        ]
    )


@dataclass
class Action:
    """A parameterized routine or a prefix ending at a selected state update."""

    spec: dict
    summary: Summary
    defaults: list

    def bind(self, index, state):
        """Use fresh symbols for unspecified arguments on every invocation."""
        supplied = self.spec.get("args", [])
        args = [
            z3.BitVec(f"param_{index}_{i}", 16) if n is None else word(number(n))
            for i, n in enumerate(supplied)
        ]
        return self.summary.bind(state, args, self.defaults), args


def actions(model, compiler, query):
    """Validate requested roots and prefix sites against the transition index."""
    depth = number(query.get("depth", 1))
    sites = {(w["routine"], w["pc"]) for w in model["transitions"]}
    for spec in query["actions"]:
        if set(spec) - {"routine", "args", "through"}:
            raise ValueError(f"unexpected action option in {spec}")
        root = spec["routine"]
        pc = spec.get("through")
        if pc is not None and (root, pc) not in sites:
            raise ValueError(f"no transition at {pc} in routine {root}")
        defaults = model["functions"][str(root)]["defaults"]
        if len(spec.get("args", [])) > min(3, len(defaults)):
            raise ValueError(f"too many parameters for {root}")
        yield Action(spec, compiler.summary(root, depth, pc), defaults)


def regress(choices, index, post, gap):
    """Prepend one invocation to a goal and its incomplete-path condition."""
    decision = z3.Int(f"action_{index}")
    live = []
    uncertain = []
    state = ENTRY
    terminal = index == 0 and any(
        action.spec.get("through") is not None for action in choices
    )
    for i, action in enumerate(choices):
        if (action.spec.get("through") is not None) != terminal:
            continue
        relation, _ = action.bind(index, ENTRY)
        chosen = decision == i
        live.append(z3.And(chosen, relation.live))
        uncertain.append(z3.And(chosen, relation.gap))
        state = z3.If(chosen, relation.memory, state)
    reached = z3.Or(*live)
    after = (ENTRY, state)
    return z3.And(reached, z3.substitute(post, after)), z3.Or(
        *uncertain, z3.And(reached, z3.substitute(gap, after))
    )


def witness(solution, choices, length, memory, watch):
    """Evaluate the chosen sequence in execution order."""

    def evaluate(expr):
        return solution.eval(expr, model_completion=True).as_long()

    def observe(state):
        return {key: evaluate(memory.read(state, key)) for key in watch}

    steps = []
    state = ENTRY
    for index in reversed(range(length)):
        selected = evaluate(z3.Int(f"action_{index}"))
        relation, args = choices[selected].bind(index, state)
        state = relation.memory
        steps.append(
            {
                "action": selected,
                "args": [evaluate(arg) for arg in args],
                "after": observe(state),
            }
        )
    return {"before": observe(ENTRY), "steps": steps}


def check(solver, condition):
    """Use a temporary solver scope for the next obligation."""
    solver.push()
    solver.add(condition)
    status = solver.check()
    model = solver.model() if status == z3.sat else None
    solver.pop()
    return status, model


def required(solver, post, memory, initial):
    """Test each witness value by searching for a counterexample."""
    return {
        key: value
        for key, value in initial.items()
        if check(solver, z3.And(post, field(memory, key) != value))[0] == z3.unsat
    }


def search(solver, compiler, choices, query):
    """Search positive plan lengths and distinguish infeasibility from gaps."""
    memory = compiler.memory
    watch = sorted(
        set(query.get("watch", []))
        | query.get("before", {}).keys()
        | query["goal"].keys()
    )
    for key in watch:
        field(memory, key)
    solver.add(
        *[
            z3.ULE(memory.read(ENTRY, f"parent:{obj}"), memory.count)
            for obj in range(1, memory.count + 1)
        ]
    )
    solver.add(facts(memory, query.get("before", {})))
    with tqdm(total=number(query.get("limit", 1)), unit="step") as progress:
        return bounded(
            solver, choices, (memory, watch), facts(memory, query["goal"]), progress
        )


def bounded(solver, choices, observations, post, progress):
    """Regress goals and unsupported paths at increasing positive lengths."""
    memory, watch = observations
    gap = z3.BoolVal(False)
    partial = False
    for index in range(progress.total):
        post, gap = regress(choices, index, post, gap)
        status, solution = check(solver, post)
        progress.update()
        if status == z3.unknown:
            return {"status": "unknown", "reason": solver.reason_unknown()}
        incomplete = check(solver, gap)[0] != z3.unsat
        if solution is not None:
            result = witness(solution, choices, index + 1, memory, watch)
            result.update(status="sat", shortest=not partial, incomplete=incomplete)
            if not incomplete:
                result["required_at_length"] = required(
                    solver, post, memory, result["before"]
                )
            return result
        partial |= incomplete
    return {"status": "unknown" if partial else "unsat", "incomplete": partial}


def solve(model, query):
    """Solve a JSON request against a model produced by tools.model."""
    extra = set(query) - {
        "actions",
        "before",
        "goal",
        "watch",
        "limit",
        "depth",
        "unroll",
        "timeout_ms",
        "story_sha256",
    }
    if (
        extra
        or not query.get("goal")
        or not query.get("actions")
        or not query.get("limit", 1)
    ):
        raise ValueError(
            f"expected actions, goal and positive limit, unexpected keys {sorted(extra)}"
        )
    if query.get("story_sha256", model["story_sha256"]) != model["story_sha256"]:
        raise ValueError("story mismatch")
    compiler = Compiler(model, number(query.get("unroll", 0)))
    choices = list(actions(model, compiler, query))
    solver = z3.Solver()
    solver.set(timeout=number(query.get("timeout_ms", 0), 2**31 - 1))
    report = search(solver, compiler, choices, query)
    report.update(
        story_sha256=model["story_sha256"], unsupported=sorted(compiler.unsupported)
    )
    return report


def main(argv=None):
    """Print a bounded relational query result."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("query", type=Path)
    args = parser.parse_args(argv)
    try:
        result = solve(
            *(
                json.loads(p.read_text(encoding="utf-8"))
                for p in (args.model, args.query)
            )
        )
    except (ValueError, KeyError, TypeError) as exc:
        parser.error(str(exc))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()

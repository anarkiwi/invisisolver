"""Plan simultaneous V3 state predicates from boot and verify them in the VM."""

import argparse
import json
from pathlib import Path

from tools import finite_plan, location_ir, location_plan, task_plan


def missing_fields(initial, tests):
    """Structural queries lower to concrete parent and attribute guards."""
    return {
        key
        for key, _, _ in tests
        if key not in initial and not key.startswith(("child:", "access:", "within:"))
    }


def supported(initial, arcs, excluded):
    """Reject whole operations with fields absent from the prompt model."""
    for arc in arcs:
        rule = arc.rule
        fields = missing_fields(initial, rule.get("guards", ()))
        fields.update(rule.get("effects", {}))
        fields.update(rule.get("deltas", {}))
        missing = fields - initial.keys()
        if missing:
            excluded.update(missing)
        else:
            yield arc


def solve(args):
    """Accept exact assignments or lifted membership and comparison guards."""
    compiler, arcs, _, _ = location_ir.compile_story(args)
    excluded = set()
    arcs = list(supported(compiler.initial, arcs, excluded))
    table = location_plan.Table(
        arcs, compiler.initial, compiler.rooms, compiler.boundaries
    )
    tests = args.goal
    if isinstance(tests, dict):
        tests = [(k, [v], True) for k, v in tests.items()]
    if missing := missing_fields(compiler.initial, tests):
        return {"status": "unknown goal fields", "fields": sorted(missing)}
    result = location_ir.solve(args, compiler, table, args.room, tests)
    result["excluded_fields"] = sorted(excluded)
    if "path" in result:
        order = task_plan.causal_order([table.arcs[i] for i in result["path"]])
        result["dependencies"] = list(order.edges(data=True))
        replay = result["replay"]
        result["status"] = replay["status"]
        if replay["status"] == "predicates reached":
            commands = replay["commands"]
            state = compiler.initial.copy()
            state.update(location_ir.observed(args, commands, len(commands) + 1))
            result["room"] = state[location_ir.HERE]
            goals = finite_plan.normalize(result["bindings"])
            result["values"] = {k: state[k] for k in goals}
            if not finite_plan.satisfies(goals, state) or (
                args.room is not None and result["room"] != args.room
            ):
                result["status"] = "final state mismatch"
    return result


def main(argv=None):
    """Read only the story, requested predicates and runtime options."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--goal", type=json.loads, required=True)
    parser.add_argument("--room", type=int)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--limit", type=int, default=10000)
    print(json.dumps(solve(parser.parse_args(argv))))


if __name__ == "__main__":
    main()

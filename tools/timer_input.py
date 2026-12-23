"""Extract V3 timer row addresses and nominal wait decrements from SSA and boot."""

import argparse
import json
from pathlib import Path

from tools import clock_model, dispatch, panel, world
from tools.clock_model import definition
from tools.zil import word
from tools.execute_ir import signed


def _args(fn, atom, op):
    expr = definition(fn, atom)
    return expr["args"] if expr.get("op") == op else ()


def _guards(fn, pc):
    """Yield expressions whose false branch dominates the instruction."""
    for site, outcome in fn["guards"].get(str(pc), ()):
        if not outcome:
            yield definition(fn, fn["tests"][str(site)]["value"])


def _wait_step(fn, clock, tick):
    """Recover a wait handler's fixed tick or nominal dispatch loop trip count."""
    for e in fn["effects"]:
        if "global" in tick and e["op"] == {"store_global": tick["global"]["slot"]}:
            if e["pc"] in fn["blocks"][str(fn["entry"])]:
                yield e["args"][0].get("word")
        if (
            "word" not in tick
            or e["op"] != "call"
            or e["args"] != [{"word": clock // 2}]
        ):
            continue
        for test in _guards(fn, e["pc"]):
            if test.get("op") != "signed_lt" or test["args"][1] != {"word": 0}:
                continue
            counter = test["args"][0]
            dec = _args(fn, counter, "sub")
            if not dec or dec[1] != {"word": 1}:
                continue
            join = definition(fn, dec[0])
            if "phi" in join.get("op", {}) and counter in join["args"]:
                yield from (
                    fn["defaults"][arg["input"]] * tick["word"]
                    for arg in join["args"]
                    if "input" in arg
                )


def _step(ir, clock, tick):
    grammar = ir["grammar"]
    steps = {
        n
        for form in grammar["forms"]
        if not form["arity"]
        and any("wait" in grammar["verbs"][str(t["verb"])] for t in form["templates"])
        for n in _wait_step(
            ir["functions"].get(str(form["routine"]), {"effects": []}), clock, tick
        )
    }
    return steps.pop() if len(steps) == 1 else None


def _layout(fn, row, boot):
    """Infer the whole writable queue from the cursor recurrence and end test."""
    slots = set(dispatch.bases(fn, row))
    if len(slots) != 1:
        return
    slot = slots.pop()
    base = word(boot, word(boot, 12) + 2 * slot)
    phi = definition(fn, row)
    if "phi" not in phi.get("op", {}):
        return
    strides = {
        inc[1]["word"]
        for arg in phi["args"]
        if (inc := _args(fn, arg, "add")) and inc[0] == row and "word" in inc[1]
    }
    if len(strides) != 1:
        return
    stride = strides.pop()
    for expr in fn["defs"].values():
        if expr["op"] == "eq_any" and expr["args"][0] == row and len(expr["args"]) == 2:
            end = _args(fn, expr["args"][1], "add")
            if end and end[0].get("global", {}).get("slot") == slot:
                size = end[1].get("word", 0)
                if stride and size and size % stride == 0 and base + size <= len(boot):
                    yield base, size, stride


def _columns(fn, row, column, updated, update):
    """Identify the enable check and callback guarded by countdown expiry."""
    old, tick = update
    for e in fn["effects"]:
        if e["op"] != "call" or len(e["args"]) != 1:
            continue
        target = _args(fn, e["args"][0], "word_at")
        if not target or target[0] != row or "word" not in target[1]:
            continue
        active = threshold = None
        for test in _guards(fn, e["pc"]):
            if test.get("op") == "zero":
                load = _args(fn, test["args"][0], "word_at")
                if load and load[0] == row and load[1] != column:
                    active = load[1].get("word")
            if test.get("op") == "signed_gt":
                arg, bound = test["args"]
                if "word" in bound:
                    if arg == updated:
                        threshold = signed(bound["word"])
                    elif arg == old and "word" in tick:
                        threshold = signed(bound["word"]) - tick["word"]
        if active is not None and threshold is not None:
            yield {
                "enabled": active,
                "countdown": column["word"],
                "callback": target[1]["word"],
            }, threshold


def _cells(layout, columns, step, threshold):
    base, size, stride = layout
    if (
        len(set(columns.values())) != 3
        or 2 * (max(columns.values()) + 1) > stride
        or not 0 <= threshold <= 32767
    ):
        return
    for pos in range(base, base + size, stride):
        cells = {k: pos + 2 * v for k, v in columns.items()}
        yield dict(cells, step=step, threshold=threshold)


def rows(ir, boot):
    """Include disabled and unregistered rows so later callbacks can arm them."""
    clock = clock_model.dispatcher(ir)
    if clock is None:
        return []
    fn = ir["functions"][str(clock)]
    result = []
    for row, column, value, update in clock_model.countdowns(fn):
        step = _step(ir, clock, update[1])
        if not step or step > 32767 or "word" not in column:
            continue
        for layout in _layout(fn, row, boot):
            for columns, threshold in _columns(fn, row, column, value, update):
                result.extend(_cells(layout, columns, step, threshold))
    return result


def extract(story, solver, seed=1):
    """Lift the dispatcher and read the table base at the first input prompt."""
    data = story.read_bytes()
    ir, _ = dispatch.expand(solver, story, data, world.inventory(data), ["--handlers"])
    boot = bytearray(data[: word(data, 14)])
    first = panel.trace_report(solver, story, seed, [], ["--prompt-bytes"])["turns"][0]
    for offset, byte in first["bytes"]:
        boot[offset] = byte
    return rows(ir, boot)


def main(argv=None):
    """Write timer inputs for the native search."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--seed", type=int, default=1)
    args = parser.parse_args(argv)
    print(json.dumps(extract(args.story, args.solver, args.seed)))


if __name__ == "__main__":
    main()

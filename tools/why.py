"""Print the alternatives and requirements that `--ir --why` finds for a goal."""

import argparse
import json
from pathlib import Path
import subprocess


def summarize(way, names):
    """Describe how one alternative is reached, without its requirements."""

    def named(number):
        return f"{number} ({names.get(str(number), '?')})"

    if "command" in way:
        kind = "before command" if way["before"] else "command"
        return f"{kind} {way['action']}: " + ", ".join(way["command"])
    if "handler" in way:
        return f"handler of object {named(way['handler']['object'])}"
    if "exit" in way:
        words = "/".join(way["exit"]["directions"] or ["?"])
        return f"go {words} from {named(way['exit']['room'])}"
    if "timer" in way:
        return f"timer set at {way['timer']['pc']}"
    if "pc" in way:
        kind = "restore" if way.get("restores") else "instruction"
        return f"{kind} {way['pc']} in routine {way['routine']}"
    return ", ".join(f"{key} {value}" for key, value in way.items() if key != "needs")


def describe(test, why):
    """Replace a tested action number with the commands that select it."""
    field, equal, words = test.rpartition("=")
    actions = {f"global:{slot}" for slot in why["roles"]["action"]}
    if field.rstrip("!") not in actions:
        return test
    forms = [why["commands"].get(n, [f"action {n}"])[0] for n in words.split("|")]
    return f"command{'!' * field.endswith('!')}{equal}{'|'.join(forms)}"


def render(why, names):
    """Yield an indented tree. A repeated requirement refers to its first copy."""
    seen = set()
    pending = [(0, why["goal"])]
    while pending:
        depth, key = pending.pop()
        pad = "  " * depth
        if not isinstance(key, str):
            tests = why["tests"].get(str(key.get("condition")), [])
            named = ", ".join(describe(test, why) for test in tests)
            when = f" when tests involve {named}" if tests else ""
            yield f"{pad}- {summarize(key, names)}{when}"
            needs = key.get("needs") or key.get("timer", {}).get("needs", [])
            callers_last = sorted(needs, key=lambda n: n.startswith("routine:"))
            pending.extend((depth + 1, need) for need in reversed(callers_last))
            continue
        row = why["graph"].get(key)
        if row is None:
            yield f"{pad}{key} [goal]"
        elif key in seen:
            yield f"{pad}{key} [above]"
        else:
            seen.add(key)
            ways = row.get("any")
            rest = {k: v for k, v in row.items() if k not in ("any", "all")}
            yield pad + key + (f" {rest}" if rest else "")
            pending.extend((depth + 1, way) for way in reversed(ways or []))
            pending.extend((depth + 1, need) for need in row.get("all", []))


def main(argv=None):
    """Query the solver and print the graph as text."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("goal", help="room=NAME, FIELD=VALUE or FIELD!=VALUE")
    parser.add_argument("--deep", action="store_true", help="follow tested fields")
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    args = parser.parse_args(argv)
    command = [args.solver, args.story, "--ir", f"--why={args.goal}"]
    report = json.loads(
        subprocess.check_output(command + ["--deep"] * args.deep, text=True)
    )
    print("\n".join(render(report["why"], report["objects"])))


if __name__ == "__main__":
    main()

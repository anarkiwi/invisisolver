"""Lift V3 stories with every routine reached through recovered call targets."""

from collections import defaultdict
import hashlib
import json
import subprocess


def labels(calls):
    """Name the story data or registration site binding each routine."""
    bindings = defaultdict(set)
    for site in calls:
        for routine, sources in site["targets"].items():
            for source in sources:
                if source == "literal":
                    continue
                ((kind, where),) = source.items()
                match kind:
                    case "property" | "exit":
                        name = f"property:{where['object']}:{where['number']}"
                    case "queued":
                        name = f"callback:{where['pc']}"
                    case "passed":
                        name = f"passed:{where['pc']}"
                    case _:
                        name = f"{kind}:{where}"
                bindings[int(routine)].add(name)
    return bindings


def expand(solver, path, story, options):
    """Return the closed IR and the bindings of dispatched routines."""
    ir = json.loads(
        subprocess.check_output([solver, path, "--ir", "--dispatch", *options])
    )
    if ir["story_sha256"] != hashlib.sha256(story).hexdigest():
        raise ValueError("IR story mismatch")
    ir.setdefault("grammar", {"directions": {}, "forms": []})
    roots = labels(ir.get("calls", []))
    entry = int.from_bytes(story[6:8], "big") - 1
    if str(entry) in ir["functions"]:
        roots[entry].add("entry")
    return ir, {pc: sorted(names) for pc, names in roots.items()}

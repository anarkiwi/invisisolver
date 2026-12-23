"""Ground unary object effects and directional exits using static grammar evidence."""

from collections import defaultdict

from tools import action_model, action_sites, dispatch, domains, finite_plan, invert
from tools.flow import ALL
from tools.transition_memory import Memory


def table_entries(flow, row, memory):
    """Read initial candidates from a bounded table load with a unique base."""
    routine = flow.routines[str(row["routine"])]
    expr = routine.fn["defs"].get(str(row["value"].get("ref")))
    if not expr or expr["op"] not in ("word_at", "byte_at"):
        return
    base, indices = (
        routine.transfer(a, expr["pc"]).apply(flow.values) for a in expr["args"]
    )
    if base.bit_count() != 1 or not indices or indices == ALL:
        return
    address = base.bit_length() - 1
    width = 2 if expr["op"] == "word_at" else 1
    if address + width * indices.bit_length() > min(len(memory.data), 65536):
        return
    for i in domains.members(indices):
        yield memory.load(expr["op"], [address, i])


def actor_values(report, roles, flow, data):
    """Follow actor assignments through forwarded parameters and indexed reads."""
    arguments = dispatch.arguments(report["functions"])
    memory = Memory(data, report["fields"])
    for row in report["transitions"]:
        if roles.get(row["target"]) != "actor":
            continue
        root = str(row["routine"])
        atom = row["value"]
        if "input" in atom:
            yield from arguments.get((root, atom["input"]), ())
        term = flow.routines[root].transfer(atom, row["pc"])
        bits = term.apply(flow.values)
        if bits.bit_length() <= len(report["objects"]) + 1:
            yield from domains.members(bits)
        yield from table_entries(flow, row, memory)


def recipients(report, sites):
    """Find fixed recipients of the grammar transfer for GET."""
    for form in report["grammar"]["forms"]:
        if any(t["template"] == "get <direct>" for t in form["templates"]):
            for site in sites[form["routine"]]:
                if (
                    site["op"] == "move"
                    and site["object"] == "direct"
                    and isinstance(site["value"], int)
                ):
                    yield site["value"]


def motion_forms(report):
    """Select parser forms that accept a direction."""
    return [
        form
        for form in report["grammar"]["forms"]
        if any(t["template"] == "go <direct>" for t in form["templates"])
    ]


def motion_functions(report, source):
    """Recover movement helpers hidden behind a computed variable access."""
    functions = report["functions"]
    missing = {
        form["routine"]
        for form in motion_forms(report)
        if str(form["routine"]) not in functions
    }
    if missing:
        return functions | dispatch.paths(source, missing)["functions"]
    return functions


def room_slot(functions, roles, players):
    """Infer the room copy from an actor move followed by a store of its input."""
    candidates = set()
    for fn in functions.values():
        stores = action_sites.global_stores(fn)
        moves_by_pc = {e["pc"]: e["args"] for e in fn["effects"] if e["op"] == "move"}
        if not stores or not moves_by_pc:
            continue
        for block, pcs in fn["blocks"].items():
            following = fn["exits"][block].get("pc")
            for pc, nxt in zip(pcs, [*pcs[1:], following], strict=True):
                if pc not in moves_by_pc or nxt not in stores:
                    continue
                obj, dest = moves_by_pc[pc]
                slot = obj.get("global", {}).get("slot")
                if obj.get("word") in players or roles.get(f"global:{slot}") == "actor":
                    if "input" in dest and stores[nxt]["args"] == [dest]:
                        candidates.add(stores[nxt]["op"]["store_global"])
    return f"global:{candidates.pop()}" if len(candidates) == 1 else None


def moves(report, players, room):
    """Use decoded room adjacency, recording door checks as unresolved."""
    for form in motion_forms(report):
        for row in report["exits"]:
            if not row.get("to") or str(row["to"]) not in report["objects"]:
                continue
            field = row["field"]
            direction = int(field.split(":")[2])
            path = row.get("path", {})
            for actor in players:
                key = f"parent:{actor}"
                guards = [[key, [row["object"]], True]]
                if "condition" in row:
                    guards.append([row["condition"], [0], False])
                rule = {
                    "routine": row.get("routine", form["routine"]),
                    "pc": path.get("pc"),
                    "exit": field,
                    "effects": {**path.get("effects", {}), key: row["to"]},
                    "guards": guards + path.get("guards", []),
                    "params": [["direct", [direction], True], ["actor", [actor], True]]
                    + path.get("params", []),
                    "actions": [form["action"]],
                    "gaps": [field] if "door" in row else path.get("gaps", []),
                }
                if room:
                    rule["effects"][room] = row["to"]
                if finite_plan.compatible(rule):
                    yield rule


def instances(site, players, nouns):
    """Share each command variable across every guard and assignment."""
    terms = set(invert.pattern(site))
    for guard in site["guards"]:
        terms.update(guard)
    variables = terms.intersection(("direct", "indirect", "room"))
    if "room" in variables or len(variables) > 1:
        return
    role = next(iter(variables), None)
    for actor in players if "actor" in terms else [None]:
        for obj in nouns if role else [None]:
            args = {role: obj} if role else {}
            if actor:
                args["actor"] = actor
            if args and (write := action_model.ground(site, args)):
                yield args, write


def ground(report, roles, nouns, flow, data):
    """Retain helper call context when lifting grammar-local schemas."""
    sites = action_sites.compile_sites(report)
    players = sorted(
        (set(actor_values(report, roles, flow, data)) | set(recipients(report, sites)))
        & set(map(int, report["objects"]))
    )
    yield from moves(report, players, room_slot(report["motion"], roles, players))
    yield from ground_sites(report, sites, players, nouns)


def ground_sites(report, sites, players, nouns):
    """Bind grammar sites using a shared actor set."""
    actions = defaultdict(set)
    for form in report["grammar"]["forms"]:
        actions[form["routine"]].add(form["action"])
    for root, group in sites.items():
        for site in group:
            for params, write in instances(site, players, nouns):
                obj, slot, value = write["effect"]
                yield {
                    "routine": site["owner"],
                    "pc": site["pc"],
                    "effects": {invert.field(obj, slot): value},
                    "guards": [
                        [invert.field(o, f), [v], True] for o, f, v in write["guards"]
                    ],
                    "params": [[k, [v], True] for k, v in params.items()],
                    "actions": sorted(actions[root]),
                    "gaps": site["skipped_guards"],
                }

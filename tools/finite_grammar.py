"""Ground unary object effects and directional exits using static grammar evidence."""

from collections import defaultdict, namedtuple
from itertools import permutations

from tools import action_model, action_sites, dispatch, domains, finite_plan, invert
from tools.flow import ALL
from tools.transition_memory import Memory


def decimal_accumulator(fn, value):
    """Recognize a loop-carried decimal accumulator over ASCII byte loads."""
    defs = fn["defs"]

    def operands(atom, op):
        expr = defs.get(str(atom.get("ref")), {})
        return expr["args"] if expr.get("op") == op else ()

    phi = defs.get(str(value.get("ref")), {})
    if not isinstance(phi.get("op"), dict) or "phi" not in phi["op"]:
        return False
    for incoming in phi["args"]:
        terms = operands(incoming, "add")
        for scale, digit in permutations(terms, 2):
            factors = operands(scale, "mul")
            diff = operands(digit, "sub")
            if (
                value in factors
                and {"word": 10} in factors
                and diff
                and diff[1] == {"word": ord("0")}
                and operands(diff[0], "byte_at")
            ):
                return True
    return False


def number_slots(functions):
    """Pair a decimal accumulator with the dictionary token stored and returned."""
    for fn in functions.values():
        tokens = {
            e["args"][-1]["word"]
            for e in fn["effects"]
            if e["op"] == "store_word" and "word" in e["args"][-1]
        }
        if not tokens:
            continue
        tokens.intersection_update(
            edge.get("return", {}).get("word") for edge in fn["exits"].values()
        )
        if len(tokens) == 1:
            token = tokens.pop()
            for store in action_sites.global_stores(fn).values():
                if decimal_accumulator(fn, store["args"][0]):
                    yield f"global:{store['op']['store_global']}", token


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


Motion = namedtuple("Motion", "root move store actor index room")


def motion_pairs(functions, roles, players):
    """Infer the room copy from an actor move followed by a store of its input."""
    for root, fn in functions.items():
        stores = action_sites.global_stores(fn)
        moves_by_pc = {e["pc"]: e["args"] for e in fn["effects"] if e["op"] == "move"}
        if not stores or not moves_by_pc:
            continue
        for block, pcs in fn["blocks"].items():
            exit_op = fn["exits"][block]
            exit_op = exit_op.get("pc") if isinstance(exit_op, dict) else None
            for pc, nxt in zip(pcs, [*pcs[1:], exit_op], strict=True):
                if pc not in moves_by_pc or nxt not in stores:
                    continue
                obj, dest = moves_by_pc[pc]
                slot = obj.get("global", {}).get("slot")
                if obj.get("word") in players or roles.get(f"global:{slot}") == "actor":
                    if "input" in dest and stores[nxt]["args"] == [dest]:
                        yield Motion(
                            int(root),
                            pc,
                            nxt,
                            obj,
                            dest["input"],
                            f"global:{stores[nxt]['op']['store_global']}",
                        )


def moves(report, players, room, sites=None):
    """Bind door exits to the grammar's OPEN predicate when uniquely identified."""
    open_bit = action_sites.open_bit(report, sites)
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
                gaps = path.get("gaps", [])
                if "door" in row:
                    if open_bit is None or str(row["door"]) not in report["objects"]:
                        gaps = [*gaps, field]
                    else:
                        guards.append(
                            [f"attribute:{row['door']}:{open_bit}", [1], True]
                        )
                rule = {
                    "routine": row.get("routine", form["routine"]),
                    "pc": path.get("pc"),
                    "exit": field,
                    "effects": {**path.get("effects", {}), key: row["to"]},
                    "guards": guards + path.get("guards", []),
                    "params": [["direct", [direction], True], ["actor", [actor], True]]
                    + path.get("params", []),
                    "actions": [form["action"]],
                    "gaps": gaps,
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


def literal_moves(fn, helpers, objects):
    """Resolve only actual object literals at the helper's destination position."""
    for e in fn["effects"]:
        if e["op"] != "call":
            continue
        target, *args = e["args"]
        pair = helpers.get(2 * target.get("word", 0))
        if pair and pair.index < len(args):
            value = args[pair.index].get("word")
            if str(value) in objects:
                yield e["pc"], pair, value

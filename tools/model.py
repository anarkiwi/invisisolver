"""Recover a searchable field and guarded transition model from V3 story IR."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from tools.dispatch import expand
from tools.domains import solve, violations, domain, contains
from tools.flow import ALL
from tools.transitions import LINKS, enrich, accesses
from tools.world import inventory


def exits(fields, directions):
    """Decode Infocom direction property payloads using the grammar."""
    for key, field in fields.items():
        if not key.startswith("property:"):
            continue
        _, obj, number = key.split(":")
        if number not in directions:
            continue
        data = field["initial"].to_bytes(field["width"], "big")
        row = {"object": int(obj), "field": key, "directions": directions[number]}
        match data:
            case bytes() if len(data) == 1:
                row["to"] = data[0]
            case bytes() if len(data) == 3 and data[2] == 0:
                row["routine"] = int.from_bytes(data[:2], "big") * 2
            case bytes() if len(data) == 4 and data[1] >= 16:
                row.update(to=data[0], condition=f"global:{data[1]-16}")
            case bytes() if len(data) == 5:
                row.update(to=data[0], door=data[1])
        yield row


def deltas(turn):
    """Translate VM prompt differences to the static field namespace."""
    for item in turn["globals"]:
        yield f"global:{item['global']}", item["before"], item["after"]
    for obj in turn["objects"]:
        number = obj["id"]
        for kind in LINKS:
            if kind in obj:
                yield f"{kind}:{number}", *obj[kind]
        for value, label in enumerate(("cleared", "set")):
            for bit in obj[label]:
                yield f"attribute:{number}:{bit}", 1 - value, value
        for item in obj["properties"]:
            yield f"property:{number}:{item['id']}", int.from_bytes(
                bytes(item["before"]), "big"
            ), int.from_bytes(bytes(item["after"]), "big")


def observe(fields, trace):
    """Retain before/after witnesses at each command boundary, including boot."""
    for turn in trace.get("turns", []):
        for key, before, after in deltas(turn):
            fields[key].setdefault("changes", []).append([turn["turn"], before, after])


def materialize(fields, access, story):
    """Resolve constant indices through literal or unwritten global bases."""
    for key in access:
        if "*" in key:
            continue
        field = {}
        if key.startswith("array:"):
            _, slot, idx, width = key.split(":")
            base = f"global:{slot}"
            if "write" in access.get(base, {}):
                continue
            field["base"] = base
            pos = (fields[base]["initial"] + int(idx) * int(width)) % 65536
        elif key.startswith("table:"):
            _, address, width = key.split(":")
            pos = int(address)
        else:
            continue
        size = int(width)
        if pos + size <= len(story):
            fields[key] = {
                **field,
                "address": pos,
                "width": size,
                "initial": int.from_bytes(story[pos : pos + size], "big"),
            }


def overlaps(fields):
    """Track intersecting byte ranges, distinguishing independent bits."""
    owners = defaultdict(set)
    for key, field in fields.items():
        for pos in range(field["address"], field["address"] + field["width"]):
            owners[pos].add(key)
    for group in owners.values():
        if len(group) > 1:
            for key in group:
                aliases = {
                    other
                    for other in group
                    if other != key
                    and not ("mask" in fields[key] and "mask" in fields[other])
                }
                if aliases:
                    fields[key].setdefault("overlaps", set()).update(aliases)
    for field in fields.values():
        if "overlaps" in field:
            field["overlaps"] = sorted(field["overlaps"])


def action_index(ir):
    """Connect writes to actions through lifted call summaries."""
    actions = defaultdict(set)
    for form in ir["grammar"]["forms"]:
        for root in (form["routine"], form["preaction"]):
            summary = ir["summaries"].get(str(root), {})
            for pc in summary.get("effects", []):
                actions[pc].add(form["action"])
    return actions


def specialize(row, flow):
    """Annotate guarded writes without discarding their original selectors."""
    routine = flow.routines[str(row["routine"])]

    def possible(atom):
        term = routine.transfer(atom, row["pc"])
        if term.node and term.node not in flow.values:
            return ALL
        return term.apply(flow.values)

    if "word" not in row["value"]:
        bits = possible(row["value"])
        if bits != ALL:
            row["value_domain"] = domain(bits)
    kind, *parts = row["target"].split(":")
    if "*" not in parts:
        return
    if kind == "table":
        base, idx = (possible(arg) for arg in row["args"][:2])
        if base.bit_count() == idx.bit_count() == 1:
            address = (
                base.bit_length() - 1 + int(parts[1]) * (idx.bit_length() - 1)
            ) % 65536
            row["bounds"] = {"0": domain(1 << address)}
        return
    for i, part in enumerate(parts):
        if part == "*":
            bits = possible(row["args"][i])
            if bits != ALL:
                row.setdefault("bounds", {})[str(i)] = domain(bits)


def affects(row, keys):
    """Match an indirect selector and its argument restrictions to storage."""
    if row["target"] in keys:
        return True
    kind, *pattern = row["target"].split(":")
    for key in keys:
        family, *args = key.split(":")
        if family in LINKS and family + ":*" in row.get("relinks", []):
            return True
        if family != kind or "*" not in pattern:
            continue
        if all(p in ("*", a) for p, a in zip(pattern, args, strict=True)) and all(
            contains(bounds, int(args[int(i)]))
            for i, bounds in row.get("bounds", {}).items()
        ):
            return True
    return False


def build(story, fields, ir):
    """Combine initial storage, access indexes, SSA and runtime witnesses."""
    return build_with_flow(story, fields, ir)[0]


def build_with_flow(story, fields, ir):
    """Retain the solved SSA transfers for clients resolving indirect operands."""
    writes, access, copies = accesses(ir)
    actions = action_index(ir)
    for row in writes:
        row["actions"] = sorted(actions[row["pc"]])
    materialize(fields, access, story)
    overlaps(fields)
    flow = solve(fields, writes, ir)
    for row in writes:
        specialize(row, flow)
    enrich(fields, access, copies, len(ir["objects"]))
    trace = ir.get("trace", {})
    observe(fields, trace)
    return {
        "version": 2,
        "story_sha256": ir["story_sha256"],
        "objects": ir["objects"],
        "stats": {
            **ir["stats"],
            "fields": Counter(k.split(":")[0] for k in fields),
            "transitions": len(writes),
            "symbolic_targets": sum(w["target"] not in fields for w in writes),
            "bounded_targets": sum("bounds" in w for w in writes),
            "domain_violations": list(violations(fields)),
            "observed_fields": sum("changes" in f for f in fields.values()),
        },
        "fields": fields,
        "selectors": {
            key: {name: sorted(values) for name, values in row.items()}
            for key, row in access.items()
            if key not in fields
        },
        "transitions": writes,
        "exits": list(exits(fields, ir["grammar"]["directions"])),
        "rules": ir["event_rules"],
        "grammar": ir["grammar"],
        "opaque": ir["opaque"],
        "functions": ir["functions"],
        "summaries": ir["summaries"],
        "trace": trace,
    }, flow


def focus(model, key):
    """Find potential writes, including symbolic targets and physical aliases."""
    field = model["fields"][key]
    keys = {key, *field.get("overlaps", [])}
    targets = set(keys)
    targets.update(
        s for k in list(targets) for s in model["fields"][k].get("selectors", [])
    )
    writes = [w for w in model["transitions"] if affects(w, keys)]
    return {
        "field": key,
        "storage": field,
        "selectors": {
            k: model["selectors"][k] for k in targets if k in model["selectors"]
        },
        "transitions": writes,
        "definitions": {
            str(w["routine"]): model["functions"][str(w["routine"])]["defs"]
            for w in writes
        },
    }


def object_view(report, number):
    """Display the initial object, dispatch bindings and indexed state changes."""
    keys = {
        k: f
        for k, f in report["fields"].items()
        if k.split(":")[0] in (*LINKS, "attribute", "property")
        and k.split(":")[1] == number
    }
    selectors = {name for f in keys.values() for name in f.get("selectors", [])}
    return {
        "object": number,
        "name": report["objects"][number],
        "fields": keys,
        "handlers": {
            source: pc
            for pc, sources in report["dispatch"].items()
            for source in sources
            if source in keys
        },
        "exits": [row for row in report["exits"] if str(row["object"]) == number],
        "direct": [w for w in report["transitions"] if w["target"] in keys],
        "possible_writes": [w["pc"] for w in report["transitions"] if affects(w, keys)],
        "indirect": {name: report["selectors"][name] for name in sorted(selectors)},
    }


def main(argv=None):
    """Emit JSON for the whole model or a single field."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    view = parser.add_mutually_exclusive_group()
    view.add_argument("--field")
    view.add_argument("--object")
    parser.add_argument("--entry-only", action="store_true")
    parser.add_argument("--trace", type=Path)
    parser.add_argument("--seed", type=int, default=1)
    view.add_argument("--stats", action="store_true")
    args = parser.parse_args(argv)
    story = args.story.read_bytes()
    fields = inventory(story)
    options = [f"--trace={args.trace}", f"--seed={args.seed}"] if args.trace else []
    if not args.entry_only:
        options.append("--handlers")
    ir, bindings = expand(args.solver, args.story, story, fields, options)
    model = build(story, fields, ir)
    model["dispatch"] = bindings
    if args.field:
        if args.field not in fields:
            parser.error(f"unknown field {args.field}")
        model = focus(model, args.field)
    elif args.object:
        if args.object not in model["objects"]:
            parser.error(f"unknown object {args.object}")
        model = object_view(model, args.object)
    elif args.stats:
        model = model["stats"]
    print(json.dumps(model))


if __name__ == "__main__":
    main()

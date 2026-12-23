"""Recover Suspended cable exchanges from object handlers and the SWAP verb."""

import json
import subprocess

import z3

from tools.symbolic import Compiler, ENTRY, word
from tools.zil import word as read_word
from tools.suspended import DIGEST

SLOTS = (174, 175)


def drop(model, guards):
    """Remove installation producers before inspecting their commands or edges."""
    wires = {guards[f"global:{slot}"] for slot in SLOTS}
    rules = [
        r
        for r in model["rules"]
        if not any(
            e["field"] == 4 and e["object"] in wires and e["after"] in (45, 50)
            for e in r["changes"]
        )
    ]
    ids = {r["id"]: i for i, r in enumerate(rules)}
    return {
        **model,
        "rules": [
            dict(r, id=ids[r["id"]], requires=[ids[p] for p in r["requires"]])
            for r in rules
        ],
    }


def spelling(data, at):
    """Decode lower-case V3 dictionary stems, including shifted hyphens."""
    chars = []
    shift = False
    for off in (at, at + 2):
        for bits in (10, 5, 0):
            code = read_word(data, off) >> bits & 31
            if code == 5:
                shift = True
            elif code >= 6:
                alphabet = (
                    " \n0123456789.,!?_#'\"/\\-:()"
                    if shift
                    else "abcdefghijklmnopqrstuvwxyz"
                )
                chars.append(alphabet[code - 6])
                shift = False
            else:
                raise ValueError("unsupported dictionary stem")
    return "".join(chars)


def adjectives(data):
    """Index ZIL adjective numbers by their dictionary addresses."""
    base = read_word(data, 8)
    header = base + 1 + data[base]
    size = data[header]
    start = header + 3
    return {
        data[i + 5 + int(data[i + 4] & 3 != 2)]: i
        for i in range(start, start + size * read_word(data, header + 1), size)
        if data[i + 4] & 32
    }


def context(fields, ir, wire, rules):
    """Join the object handler's room and displaced part with pickup and travel."""
    root = fields[f"property:{wire}:11"]["initial"] * 2
    inside = [
        d["args"]
        for d in ir["functions"][str(root)]["defs"].values()
        if d["op"] == "inside"
    ]
    (room,) = [b["word"] for a, b in inside if a.get("global", {}).get("slot") == 114]
    (old,) = [a["word"] for a, b in inside if "word" in a and b["word"] in (45, 50)]
    ((actor, pickup, travel),) = tuple(
        (e["after"], r["id"], t["id"])
        for r in rules
        for e in r["changes"]
        if e["field"] == 4 and e["object"] == wire
        for t in rules
        if t["arrival"] == [e["after"], room]
        and (t["id"] in r["requires"] or r["id"] in t["requires"])
    )
    return old, actor, room, [pickup, travel]


def effects(compiler, site, old, actor, wire):
    """Read both resulting parents and verify the global assignment at the write."""
    memory = compiler.memory
    socket = memory.fields[f"parent:{old}"]["initial"]
    state = ENTRY
    for slot, obj in ((114, actor), (127, old), (128, wire)):
        state, _ = memory.store(state, {"store_global": slot}, [word(obj)])
    for obj, parent in ((old, socket), (wire, actor)):
        state, _ = memory.store(state, "move", [word(obj), word(parent)])
    fn = compiler.functions["43458"]
    result = compiler.summary(43458, 0, site["pc"]).bind(state, [], fn["defaults"])
    solver = z3.Solver()
    solver.add(z3.simplify(result.live))
    slot = site["op"]["store_global"]
    if solver.check() != z3.sat or not z3.is_true(
        z3.simplify(memory.read(result.memory, f"global:{slot}") == wire)
    ):
        raise ValueError("unreachable installation")
    return [
        {
            "object": obj,
            "field": 4,
            "mask": 255,
            "before": before,
            "after": z3.simplify(memory.read(result.memory, f"parent:{obj}")).as_long(),
        }
        for obj, before in ((old, socket), (wire, actor))
    ]


def command(data, fields, ir, old, wire):
    """Render the two-object syntax with a common noun and distinct adjectives."""

    def nouns(obj):
        prop = fields[f"property:{obj}:16"]
        return {
            read_word(data, i)
            for i in range(prop["address"], prop["address"] + prop["width"], 2)
        }

    (noun,) = nouns(old) & nouns(wire)
    (form,) = [f for f in ir["grammar"]["forms"] if f["routine"] == 43458]
    (cmd,) = [t["template"] for t in form["templates"] if t["syntax"][6] == 2]
    adj = adjectives(data)
    for obj, token in ((old, "<direct>"), (wire, "<indirect>")):
        code = data[fields[f"property:{obj}:10"]["address"]]
        cmd = cmd.replace(token, spelling(data, adj[code]) + " " + spelling(data, noun))
    return cmd


def operator(compiler, ir, data, rules, target):
    """Bind a wire and its transporting actor to the lifted swap."""
    slot, wire = target
    fields = compiler.memory.fields
    old, actor, room, deps = context(fields, ir, wire, rules)
    (site,) = [
        e
        for e in compiler.functions["43458"]["effects"]
        if e["op"] == {"store_global": slot}
    ]
    rule = {
        "cmd": ir["objects"][str(actor)].lower()
        + ","
        + command(data, fields, ir, old, wire),
        "locations": [[actor, room]],
        "duration": 1,
        "arrival": None,
        "goal": False,
        "requires": sorted(deps),
        "changes": effects(compiler, site, old, actor, wire),
    }
    return site["pc"], deps[0], rule


def recover(solver, story, fields, guards, model):
    """Construct fresh operators without access to the withheld exchanges."""
    roots = [
        fields[f"property:{guards[f'global:{s}']}:11"]["initial"] * 2 for s in SLOTS
    ]
    ir = json.loads(
        subprocess.check_output(
            [solver, story, "--ir", "--handlers", *(f"--routine={r:x}" for r in roots)]
        )
    )
    if ir["story_sha256"] != DIGEST:
        raise ValueError("wrong story")
    fn = ir["functions"]["43458"]
    fn["effects"] = [e for e in fn["effects"] if e["pc"] != 43541]
    compiler = Compiler({"fields": fields, "functions": {"43458": fn}})
    rules = model["rules"].copy()
    evidence = []
    for slot in SLOTS:
        pc, pickup, rule = operator(
            compiler,
            ir,
            story.read_bytes(),
            model["rules"],
            (slot, guards[f"global:{slot}"]),
        )
        rule["id"] = len(rules)
        rules.append(rule)
        evidence.append({"slot": slot, "pc": pc, "pickup": pickup, "rule": rule})
    return {**model, "rules": rules}, evidence


def joint_inputs(model, evidence):
    """Schedule joint installations only after all replacement pickups."""
    pickups = {row["pickup"] for row in evidence}
    swaps = {row["rule"]["id"] for row in evidence}
    return {
        **model,
        "rules": [
            (
                dict(r, requires=sorted(set(r["requires"]) | pickups))
                if r["id"] in swaps
                else r
            )
            for r in model["rules"]
        ],
    }

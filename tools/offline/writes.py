"""Prove byte-level table-write predicates against decoded V3 instructions."""

import argparse
from collections import Counter
import json
from math import gcd
from pathlib import Path

from tqdm import tqdm
import z3

from .state import word

_WIDTH = {"storeb": 1, "storew": 2}


def _source(source):
    ((kind, number),) = source.items()
    if kind == "stack" or (kind == "variable" and 0 < number <= 255):
        return z3.BitVec(f"{kind}_{number}", 16)
    raise ValueError("invalid pre-instruction address source")


def address(site, resolve=_source):
    """Effective starting byte in terms of the pre-instruction frame."""
    total = word(site["address"]["offset"])
    for term in site["address"]["terms"]:
        total += term["scale"] * resolve(term["source"])
    return z3.simplify(total)


def writes_byte(site, byte, end):
    """Necessary and sufficient condition for a successful store to touch a byte."""
    start = address(site)
    size = site["width"]
    return z3.And(end >= size, z3.ULE(start, end - size), z3.ULT(byte - start, size))


def byte_after(site, byte, end, previous, value):
    """Substitute the selected byte through the store, preserving it on a miss or fault."""
    low = z3.Extract(7, 0, value)
    if site["width"] == 2:
        low = z3.If(byte == address(site), z3.Extract(15, 8, value), low)
    return z3.If(writes_byte(site, byte, end), low, previous)


def _inputs(ins):
    depth = 0
    for operand in ins["operands"][:2]:
        if "variable" not in operand:
            yield word(operand.get("small", operand.get("large")))
        elif operand["variable"]:
            yield z3.BitVec(f"variable_{operand['variable']}", 16)
        else:
            yield z3.BitVec(f"stack_{depth}", 16)
            depth += 1


def _sat(solver, *conditions):
    result = solver.check(*conditions)
    if result == z3.unknown:
        raise RuntimeError(solver.reason_unknown())
    return result == z3.sat


def _store(memory, start, width, value):
    data = memory
    for lane in range(width):
        shift = (width - lane - 1) * 8
        data = z3.Store(data, start + lane, z3.Extract(shift + 7, shift, value))
    return data


def _violation(site, ins, end):
    width = _WIDTH[ins["op"]]
    base, index = _inputs(ins)
    full = z3.ZeroExt(2, base) + width * z3.ZeroExt(2, index)
    start = z3.Extract(15, 0, full)
    byte = z3.BitVec("target", 16)
    valid = z3.ULT(z3.ZeroExt(1, start) + (width - 1), end)
    hit = z3.Or([byte == start + lane for lane in range(width)])
    memory = z3.Array("before", z3.BitVecSort(16), z3.BitVecSort(8))
    value = z3.BitVec("value", 16)
    data = _store(memory, start, width, value)
    expected = z3.If(valid, data[byte], memory[byte])
    return z3.Or(
        site["width"] != width,
        address(site) != start,
        writes_byte(site, byte, end) != z3.And(valid, hit),
        byte_after(site, byte, end, memory[byte], value) != expected,
    )


def prove(site, ins, end):
    """Check address, fault boundary and resulting bytes for every frame and value."""
    mismatch = _violation(site, ins, end)
    solver = z3.Solver()
    if _sat(solver, mismatch):
        raise ValueError(f"write mismatch at {site['pc']}: {solver.model()}")
    return mismatch


def _domain(value, fact):
    if "numbers" in fact:
        return z3.Or([value == n for n in fact["numbers"]])
    if "range" in fact:
        low, high, step = fact["range"]
        if step > 65535:
            return value == low
        return z3.And(value >= low, value <= high, z3.URem(value - low, step) == 0)
    return z3.BoolVal(True)


def _bounds(ins, site):
    facts = site.get("domain")
    if not facts:
        return z3.BoolVal(True)
    base, index = _inputs(ins)
    start = z3.ZeroExt(1, address(site))
    bounds = [_domain(base, facts["base"]), _domain(index, facts["index"])]
    if facts["ends"]:
        bounds.append(
            z3.Or(
                [
                    z3.And(
                        z3.UGE(start, t["start"]),
                        z3.ULE(start + site["width"], t["end"]),
                    )
                    for t in facts["ends"]
                ]
            )
        )
    return z3.And(bounds)


def _records(ir, site):
    choices = []
    for field in site.get("records", []):
        queue = ir["effect_paths"]["queues"][field["queue"]]
        base, stride = queue["initial_base"], queue["stride"]
        if base is None or not stride or field["offset"] + site["width"] > stride:
            return z3.BoolVal(True)
        distance = address(site) - base - field["offset"]
        choices.append(
            z3.And(z3.ULT(distance, queue["limit"]), z3.URem(distance, stride) == 0)
        )
    return z3.Or(choices) if choices else z3.BoolVal(True)


def _span(solver, start):
    """Find the tight unsigned interval and coarsest common stride of possible starts."""
    if not _sat(solver):
        raise ValueError("empty address domain")
    candidate = solver.model().eval(start, model_completion=True).as_long()
    if not _sat(solver, start != candidate):
        return {"single_start": candidate}
    opt = z3.Optimize()
    opt.set(priority="box")
    opt.add(*solver.assertions())
    left, right = opt.minimize(start), opt.maximize(start)
    if opt.check() != z3.sat:
        raise RuntimeError("could not project address bounds")
    low, high = left.value().as_long(), right.value().as_long()
    outside = z3.Or(z3.ULT(start, low), z3.UGT(start, high))
    if _sat(solver, outside) or not all(_sat(solver, start == n) for n in (low, high)):
        raise ValueError("unverified address bounds")
    stride = high - low
    while stride > 1 and _sat(solver, z3.URem(start - low, stride) != 0):
        stride = gcd(stride, solver.model().eval(start).as_long() - low)
    return {"start_range": [low, high, stride]}


def _classify(ir, site, ins, end, query):
    solver = z3.SolverFor("QF_BV")
    byte, hit = query
    solver.add(writes_byte(site, byte, end))
    if not _sat(solver):
        return {"alias": "fault"}
    alias = "possible" if hit is not None else "unchecked"
    for name, guard in (
        ("disjoint", z3.BoolVal(True)),
        ("domain", _bounds(ins, site)),
        ("records", _records(ir, site)),
    ):
        if not z3.is_true(guard):
            solver.add(guard)
            if not _sat(solver):
                return {"alias": "inconsistent"}
        if alias == "possible" and not _sat(solver, hit):
            alias = name
    return {"alias": alias, **_span(solver, address(site))}


def verified_sites(ir):
    """Require one certificate per decoded instruction, including shared PCs."""
    data = ir["dependencies"]["table_writes"]
    end = data["end"]
    if ir["version"] != 3 or not 0 < end <= 65536:
        raise ValueError("expected a V3 writable memory window")
    if "initial_memory" in ir:
        image = ir["initial_memory"]
        if end != min(image["static_base"], len(image["bytes"])):
            raise ValueError("wrong writable memory limit")
    pending = {
        (body["id"], ins["pc"]): ins
        for body in ir["routines"]
        for ins in body["instructions"]
        if ins["op"] in _WIDTH
    }
    for site in tqdm(data["sites"], desc="Checking store equations", unit="site"):
        key = site["routine"], site["pc"]
        ins = pending.pop(key, None)
        if ins is None:
            raise ValueError(f"extra or duplicate write {key}")
        yield site, ins, prove(site, ins, end)
    if pending:
        raise ValueError(f"missing writes {sorted(pending)}")


def _certificate(site, violation):
    solver = z3.Solver()
    solver.add(violation)
    return f"; routine {site['routine']} pc {site['pc']}\n{solver.to_smt2()}\n"


def check(ir, targets, smt=None):
    """Classify byte aliases separately from the unconditional address proof."""
    data = ir["dependencies"]["table_writes"]
    end = data["end"]
    byte = z3.BitVec("byte", 16)
    query = (byte, z3.Or([byte == b for b in sorted(targets)]) if targets else None)
    details = []
    certificates = []
    for site, ins, violation in verified_sites(ir):
        if smt is not None:
            certificates.append(_certificate(site, violation))
        kind = "symbolic" if site["address"]["terms"] else "literal"
        result = _classify(ir, site, ins, end, query)
        details.append(
            {"routine": site["routine"], "pc": site["pc"], "address": kind, **result}
        )
    if smt is not None:
        smt.write_text("(reset)\n".join(certificates), encoding="utf-8")
    return {
        "proved": len(details),
        "addresses": Counter(d["address"] for d in details),
        "alias": Counter(d["alias"] for d in details),
        "single_starts_under_assumptions": sum("single_start" in d for d in details),
        "assumptions": data["assumptions"],
        "sites": details,
    }


def main():
    """Report unconditional proofs separately from conditional disjointness."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ir", type=Path)
    parser.add_argument("--global-slot", type=int, action="append", default=[])
    parser.add_argument("--smt", type=Path)
    parser.add_argument("--attribute", type=int, action="append", default=[])
    args = parser.parse_args()
    ir = json.loads(args.ir.read_text(encoding="utf-8"))
    targets = set()
    for slot in args.global_slot:
        if not 0 <= slot < len(ir["globals"]):
            parser.error("invalid global slot")
        at = ir["globals"][slot]["offset"]
        targets.update((at, at + 1))
    for bit in args.attribute:
        if not 0 <= bit < 32:
            parser.error("invalid V3 attribute")
        targets.update(o["offset"] + bit // 8 for o in ir["objects"])
    print(json.dumps(check(ir, targets, args.smt)))


if __name__ == "__main__":
    main()

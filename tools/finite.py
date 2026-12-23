"""Compile finite guarded write prefixes from a story without command traces."""

import argparse
from collections import defaultdict
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from tools import (
    action_sites,
    bindings,
    finite_grammar,
    dispatch,
    finite_plan,
    model,
    symbolic,
    transitions,
    victory_slice,
    world,
)


def dominators(fn):
    """Index instructions guaranteed to precede a selected effect."""
    graph, _ = symbolic.structure(fn)
    parent = nx.immediate_dominators(graph, fn["entry"])
    effects = defaultdict(list)
    for effect in fn["effects"]:
        if effect["op"] != "output":
            effects[effect["pc"]].append(effect)
    paths = {}
    for block in nx.dfs_preorder_nodes(graph, fn["entry"]):
        path = () if block == fn["entry"] else paths[parent[block]]
        for pc in fn["blocks"][str(block)]:
            if pc in effects:
                path += tuple(effects[pc])
            yield (pc, path)
        paths[block] = path


def assignment(fn, effect, constants):
    """Resolve selector and value operands sharing the same guarded binding."""

    def value(atom):
        return atom.get("word", constants.get(transitions.source(fn, atom)))

    key = transitions.location(effect)
    if not key:
        return None
    parts = key.split(":")
    if "*" in parts and parts[0] in ("attribute", "property", "parent"):
        for i, part in enumerate(parts[1:]):
            if part == "*":
                parts[i + 1] = str(value(effect["args"][i]))
    return (":".join(parts), value(transitions.update(effect)))


def conditions(fn, pc, roles, fields, extra=()):
    """Partition binding constraints, persistent guards and unresolved tests."""
    guards, params, gaps, constants = ([], [], [], {})
    for site, truth in (*fn["guards"].get(str(pc), []), *extra):
        key, values, positive = victory_slice.predicate(fn, site, truth)
        if key in roles:
            params.append([roles[key], values, positive])
        elif key in fields:
            guards.append([key, values, positive])
        else:
            gaps.append(site)
        if (key in fields or key in roles) and positive and len(values) == 1:
            constants[key] = values[0]
    return (guards, params, gaps, constants)


def prefix(fn, row, path, roles, fields):
    """Accumulate ordered dominating writes through the selected instruction."""
    pc = row["pc"]
    guards, params, gaps, constants = conditions(
        fn, pc, roles, fields, row.get("extra", ())
    )
    effects = {}
    for site in path:
        effect = assignment(fn, site, constants)
        if effect is None:
            gaps.append(site["pc"])
            continue
        key, value = effect
        if (
            key in fields
            and key not in roles
            and (value is not None)
            and (value <= fields[key]["max"])
        ):
            effects[key] = value
        else:
            gaps.append(site["pc"])
    if pc in gaps and "extra" not in row:
        return None
    return {
        "routine": row["routine"],
        "pc": pc,
        "guards": guards,
        "params": params,
        "effects": effects,
        "actions": row["actions"],
        "gaps": sorted(set(gaps)),
    }


def compile_rules(report, roles):
    """Keep one alternative per write site and record omitted targets."""
    grouped = defaultdict(list)
    for row in report["transitions"]:
        grouped[row["routine"]].append(row)
    for root, rows in tqdm(grouped.items(), desc="compile", unit="routine"):
        fn = report["functions"][str(root)]
        paths = dict(dominators(fn))
        for row in rows:
            path = paths[row["pc"]]
            if rule := prefix(fn, row, path, roles, report["fields"]):
                yield rule


def exit_paths(report, roles):
    """Join each successful exit return with its dominating writes and tests."""
    for row in report["exits"]:
        if "routine" not in row:
            yield row
            continue
        fn = report["functions"].get(str(row["routine"]))
        if not fn:
            continue
        paths = dict(dominators(fn))
        for pc, value, extra in victory_slice.returns(fn):
            dest = value.get("word")
            if not dest or str(dest) not in report["objects"]:
                continue
            site = {"routine": row["routine"], "pc": pc, "extra": extra, "actions": []}
            rule = prefix(fn, site, paths[pc], roles, report["fields"])
            yield {**row, "to": dest, "path": rule}


def compile_story(story, solver, output=None, operation="output"):
    """Close the finite projection separately from the global word-flow analysis."""
    data = story.read_bytes()
    fields = world.inventory(data)
    ir, roots = dispatch.expand(solver, story, data, fields, ["--handlers"])
    report, flow = model.build_with_flow(data, fields, ir)
    report["motion"] = finite_grammar.motion_functions(
        report, (solver, story, ir["story_sha256"])
    )
    index = bindings.compile_index(story, ir)
    result = project(report, sorted(set().union(*index.nouns.values())), flow, data)
    if output is not None:
        graph = victory_slice.Slice(ir, roots, fields).trace(output, operation)
        result["victory"] = {
            "operation": operation,
            "pc": output,
            "sites": sorted(graph["sites"]),
            "rules": [
                i
                for i, r in enumerate(result["rules"])
                if f"{r['routine']}:{r['pc']}" in graph["sites"]
            ],
        }
    return result


def project(report, nouns, flow, data):
    """Project finite field assignments from the static model."""
    fields = report["fields"]
    functions, _, slots = action_sites.handler_index(report)
    roles = victory_slice.parser_roles(functions, slots)
    roles.update({f"global:{s}": role for s, role in slots.items() if role == "actor"})
    rules = list(compile_rules(report, roles))
    static = len(rules)
    report = {**report, "exits": list(exit_paths(report, roles))}
    rules.extend(finite_grammar.ground(report, roles, nouns, flow, data))
    initial = {k: f["initial"] for k, f in fields.items()}
    domains, enabled = finite_plan.closure(initial, rules)
    return {
        "story_sha256": report["story_sha256"],
        "initial": initial,
        "roles": roles,
        "forms": report["grammar"]["forms"],
        "rules": rules,
        "enabled": enabled,
        "domains": {k: sorted(v) for k, v in domains.items()},
        "words": {k: f["domain"] for k, f in fields.items() if "domain" in f},
        "stats": {
            "fields": len(fields),
            "writes": len(report["transitions"]),
            "prefixes": static,
            "rules": len(rules),
            "guarded": sum((bool(r["guards"] or r["params"]) for r in rules)),
            "enabled": len(enabled),
            "varying": sum((len(v) > 1 for v in domains.values())),
        },
    }


def main(argv=None):
    """Export the private planning model and optionally regress a joint goal."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--terminal-pc", type=int)
    parser.add_argument("--operation", choices=["output", "call"], default="output")
    parser.add_argument("--goal", type=json.loads)
    parser.add_argument("--limit", type=int, default=10000)
    args = parser.parse_args(argv)
    result = compile_story(args.story, args.solver, args.terminal_pc, args.operation)
    if args.goal:
        result["goal"] = args.goal
        result["plan"] = finite_plan.search(result, args.goal, args.limit)
    print(json.dumps(result))


if __name__ == "__main__":
    main()

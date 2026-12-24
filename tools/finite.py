"""Compile finite guarded write prefixes from a story without command traces."""

import argparse
from collections import defaultdict
from itertools import chain, product
import json
from pathlib import Path

import networkx as nx
from tqdm import tqdm

from tools import (
    action_sites,
    bindings,
    finite_grammar,
    dispatch,
    execute_ir,
    exchange,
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


def updates(rows):
    """Identify self translations already resolved by value flow."""
    return {
        row["target"]
        for row in rows
        if row.get("translation", {}).get("from") == row["target"]
        and row["translation"]["delta"]
    }


def counter_paths(fn, counters):
    """Select loop-free routines that branch on their own counter values."""
    if not counters:
        return False
    tests = (test["value"] for test in fn["tests"].values())
    if counters.isdisjoint(transitions.dependencies(fn, tests)):
        return False
    return nx.is_directed_acyclic_graph(symbolic.structure(fn)[0])


def outcomes(fn, block):
    """Preserve the polarity of both ordinary and returning edges."""
    pc = fn["blocks"][str(block)][-1]
    test = fn["tests"].get(str(pc))
    if test:
        yield test["taken"], test["nonzero"]
    yield fn["exits"][str(block)], not test["nonzero"] if test else None


def branches(fn):
    """Walk branch alternatives in instruction order, retaining joins."""
    pending = [(fn["entry"], ())]
    while pending:
        block, previous = pending.pop()
        pcs = fn["blocks"][str(block)]
        steps = previous + tuple((pc, None) for pc in pcs[:-1])
        for edge, truth in outcomes(fn, block):
            path = steps + ((pcs[-1], truth),)
            if "pc" in edge:
                pending.append((edge["pc"], path))
            elif "return" in edge:
                yield path


def operand(fn, atom, saved):
    """Return the source field and offset at the original SSA read."""
    if "word" in atom:
        return None, atom["word"]
    if "result" in atom:
        return saved.get((atom["result"], "result"))
    if "global" in atom:
        key = transitions.source(fn, atom)
        return saved.get((atom["global"]["at"], key))
    expr = fn["defs"].get(str(atom.get("ref")))
    if not expr:
        return None
    if expr["op"] in ("add", "sub"):
        left, right = expr["args"]
        if "word" in left and expr["op"] == "add":
            left, right = right, left
        if "word" in right and (base := operand(fn, left, saved)):
            sign = 1 if expr["op"] == "add" else -1
            return base[0], (base[1] + sign * right["word"]) & 65535
    return saved.get((expr["pc"], transitions.location(expr)))


def predicate(fn, pc, truth, saved):
    """Express a comparison against the entry word, including wraparound."""
    atom = fn["tests"][str(pc)]["value"]
    expr = fn["defs"].get(str(atom.get("ref")), {})
    op = expr.get("op")
    args = expr.get("args", [])
    if op in ("zero", "eq_any", "signed_lt", "signed_gt") and all(
        "word" in a for a in args[1:]
    ):
        term = operand(fn, args[0], saved)
        if term is None:
            return None
        key, offset = term
        values = [v["word"] for v in args[1:]]
        if key is None:
            return bool(execute_ir.evaluate(None, op, [offset, *values])) == truth
        if op.startswith("signed_"):
            return key, {op: values[0], "offset": offset}, truth
        return key, [(v - offset) & 65535 for v in values or [0]], truth
    return field_test(fn, pc, truth, saved)


def field_test(fn, pc, truth, saved):
    """Translate direct flag and containment tests at the SSA load site."""
    atom = fn["tests"][str(pc)]["value"]
    expr = fn["defs"].get(str(atom.get("ref")), {})
    key, values, positive = victory_slice.predicate(fn, pc, truth)
    if not key:
        return None
    read = atom.get("global", {}).get("at", expr.get("pc", pc))
    term = saved.get((read, key))
    if term is None:
        return None
    if term[0] is None:
        return (term[1] in values) == positive
    return term[0], [(v - term[1]) & 65535 for v in values], positive


class Ordered:
    """Compose complete acyclic paths with shared word updates across calls."""

    def __init__(self, report, roles, grouped):
        self.fields = report["fields"]
        self.roles = roles
        self.functions = report["functions"]
        self.rows = grouped
        self.reads = {}
        self.ops = {}

    def setup(self, root):
        """Index physical read sites and non-output effects per routine."""
        if root not in self.ops:
            fn = self.functions[str(root)]
            self.reads[root] = defaultdict(set)
            for key, at in transitions.reads(fn):
                self.reads[root][at].add(key)
            self.ops[root] = defaultdict(list)
            for effect in fn["effects"]:
                if effect["op"] != "output":
                    self.ops[root][effect["pc"]].append(effect)

    def helpers(self, root, counters):
        """Inline direct counter consumers that can overwrite the updated word."""
        for e in self.functions[str(root)]["effects"]:
            if e["op"] == "call" and len(e["args"]) == 1:
                dest = e["args"][0].get("word", 0) * 2
                touched = counters.intersection(
                    r["target"] for r in self.rows.get(dest, ())
                )
                if (
                    dest != root
                    and touched
                    and counter_paths(self.functions[str(dest)], touched)
                ):
                    yield e["pc"], dest

    def run(self, root, counters):
        """Keep an intermediate value private until the enclosing return."""
        helpers = dict(self.helpers(root, counters))
        seen = set()
        for path in branches(self.functions[str(root)]):
            for steps in self.expand(root, path, helpers):
                if rule := self.reduce(root, steps):
                    signature = json.dumps(rule, sort_keys=True)
                    if signature not in seen:
                        seen.add(signature)
                        yield rule

    def expand(self, root, path, helpers):
        """Substitute each callee alternative at its call instruction."""
        self.setup(root)
        parts = []
        current = []
        for pc, truth in path:
            if pc in helpers:
                parts.append([current])
                current = []
                child = helpers[pc]
                self.setup(child)
                parts.append(
                    [
                        [(child, p, t) for p, t in branch]
                        for branch in branches(self.functions[str(child)])
                    ]
                )
            else:
                current.append((root, pc, truth))
        for sequence in product(*parts, [current]):
            yield chain.from_iterable(sequence)

    def store(self, owner, e, values, rule, saved):
        """A later store replaces the prior constant or translation."""
        key = transitions.location(e)
        if key not in self.fields:
            rule["gaps"].append(e["pc"])
            return
        term = operand(self.functions[str(owner)], transitions.update(e), saved)
        values[key] = term
        if key in self.roles:
            rule["gaps"].append(e["pc"])
            return
        rule["effects"].pop(key, None)
        rule["deltas"].pop(key, None)
        if term and term[0] is None and term[1] <= self.fields[key]["max"]:
            rule["effects"][key] = term[1]
        elif term and term[0] == key and key.startswith("global:"):
            rule["deltas"][key] = execute_ir.signed(term[1])
        else:
            rule["gaps"].append(e["pc"])
            return
        rule["pc"] = e["pc"]
        rule["sites"].append([owner, e["pc"]])

    def reduce(self, root, steps):
        """Pull each guard back through the preceding assignments."""
        values, saved = {}, {}
        rule = {
            "routine": root,
            "guards": [],
            "params": [],
            "gaps": [],
            "effects": {},
            "deltas": {},
            "sites": [],
            "actions": sorted({a for row in self.rows[root] for a in row["actions"]}),
        }
        for owner, pc, truth in steps:
            fn = self.functions[str(owner)]
            for key in self.reads[owner].get(pc, ()):
                saved[pc, key] = values.get(key, (key, 0))
            for e in self.ops[owner].get(pc, ()):
                self.store(owner, e, values, rule, saved)
            if truth is not None:
                test = predicate(fn, pc, truth, saved)
                if test is False:
                    return None
                if test is not True:
                    self.guard(rule, pc, test)
        if rule["effects"] or rule["deltas"]:
            return rule
        return None

    def guard(self, rule, pc, test):
        """Separate parameter requirements and record unknown conditions."""
        if not test or test[0] not in self.fields:
            rule["gaps"].append(pc)
        elif test[0] in self.roles:
            rule["params"].append([self.roles[test[0]], *test[1:]])
        elif list(test) not in rule["guards"]:
            rule["guards"].append(list(test))


def initializers(fn, path):
    """Split a counter initializer by possible outcomes of a dominating draw."""
    store = path[-1]
    draws = {
        (e["pc"], "result"): (e["pc"], 0) for e in path[:-1] if e["op"] == "random"
    }
    if draws and (term := operand(fn, transitions.update(store), draws)):
        for e in path[:-1]:
            if e["pc"] == term[0] and e["op"] == "random":
                bound = execute_ir.signed(e["args"][0].get("word", 0))
                for value in range(1, bound + 1):
                    yield path[:-1] + (
                        {**store, "args": [{"word": (value + term[1]) & 65535}]},
                    )


def compile_rules(report, roles):
    """Compose tested counters and project ordinary dominating writes."""
    translated = updates(report["transitions"])
    grouped = defaultdict(list)
    for row in report["transitions"]:
        grouped[row["routine"]].append(row)
    ordered = Ordered(report, roles, grouped)
    for root, rows in tqdm(grouped.items(), desc="compile", unit="routine"):
        fn = report["functions"][str(root)]
        counters = updates(rows)
        if counter_paths(fn, counters):
            yield from ordered.run(root, counters)
            continue
        paths = dict(dominators(fn))
        for row in rows:
            path = paths[row["pc"]]
            if rule := prefix(fn, row, path, roles, report["fields"]):
                yield rule
            elif row["target"] in translated and row["target"].startswith("global:"):
                for variant in initializers(fn, path):
                    if rule := prefix(fn, row, variant, roles, report["fields"]):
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
    result = compile_ir(story, solver, data, fields, ir)
    if output is not None:
        graph = victory_slice.Slice(ir, roots, fields).trace(output, operation)
        result["victory"] = {
            "operation": operation,
            "pc": output,
            "sites": sorted(graph["sites"]),
            "rules": [
                i
                for i, r in enumerate(result["rules"])
                if any(
                    f"{owner}:{pc}" in graph["sites"]
                    for owner, pc in r.get("sites", [(r["routine"], r["pc"])])
                )
            ],
        }
    return result


def compile_ir(story, solver, data, fields, ir):
    """Project an existing lift with its dispatch evidence."""
    report, flow = model.build_with_flow(data, fields, ir)
    report["motion"] = finite_grammar.motion_functions(
        report, (solver, story, ir["story_sha256"])
    )
    index = bindings.compile_index(story, ir)
    return project(report, sorted(set().union(*index.nouns.values())), flow, data)


def movement_calls(report, roles, pairs):
    """Bind literal destinations to unconditional movement helper prefixes."""
    helpers = {}
    for pair in pairs:
        fn = report["motion"][str(pair.root)]
        entry = fn["blocks"][str(fn["entry"])]
        if "word" in pair.actor and pair.move in entry and pair.store in entry:
            helpers[pair.root] = pair
    if not helpers:
        return
    actions = defaultdict(set)
    for form in report["grammar"]["forms"]:
        actions[form["routine"]].add(form["action"])
    for caller, fn in report["functions"].items():
        paths = None
        for pc, pair, destination in finite_grammar.literal_moves(
            fn, helpers, report["objects"]
        ):
            if paths is None:
                paths = dict(dominators(fn))
            row = {
                "routine": int(caller),
                "pc": pc,
                "actions": sorted(actions[int(caller)]),
                "extra": (),
            }
            rule = prefix(fn, row, paths[pc], roles, report["fields"])
            rule["sites"] = [
                [int(caller), pc],
                [pair.root, pair.move],
                [pair.root, pair.store],
            ]
            rule["effects"].update(
                {f"parent:{pair.actor['word']}": destination, pair.room: destination}
            )
            yield rule


def ground(report, roles, nouns, flow, data):
    """Share actor and room evidence between exits and direct calls."""
    sites = action_sites.compile_sites(report)
    players = sorted(
        (
            set(finite_grammar.actor_values(report, roles, flow, data))
            | set(finite_grammar.recipients(report, sites))
        )
        & set(map(int, report["objects"]))
    )
    pairs = list(finite_grammar.motion_pairs(report["motion"], roles, players))
    rooms = {pair.room for pair in pairs}
    yield from movement_calls(report, roles, pairs)
    yield from finite_grammar.moves(
        report, players, rooms.pop() if len(rooms) == 1 else None, sites
    )
    yield from finite_grammar.ground_sites(report, sites, players, nouns)


def parser_inputs(report, data):
    """Separate command inputs from persistent fields before projection."""
    functions, _, slots = action_sites.handler_index(report)
    roles = victory_slice.parser_roles(functions, slots)
    roles.update({f"global:{s}": role for s, role in slots.items() if role == "actor"})
    numbers = set(finite_grammar.number_slots(report["functions"]))
    token = None
    if len(numbers) == 1:
        key, address = numbers.pop()
        if address + 4 <= len(data):
            token = exchange.spelling(data, address)
            roles[key] = "number"
    return roles, token


def project(report, nouns, flow, data):
    """Project finite field assignments from the static model."""
    fields = report["fields"]
    roles, token = parser_inputs(report, data)
    rules = list(compile_rules(report, roles))
    static = len(rules)
    report = {**report, "exits": list(exit_paths(report, roles))}
    rules.extend(ground(report, roles, nouns, flow, data))
    initial = {k: f["initial"] for k, f in fields.items()}
    domains, enabled = finite_plan.closure(initial, rules)
    return {
        "story_sha256": report["story_sha256"],
        "initial": initial,
        "roles": roles,
        "number_token": token,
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

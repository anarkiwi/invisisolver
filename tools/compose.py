"""Compose one parsed action and its end-of-turn routines on shared SSA state."""

from collections import defaultdict
from functools import cached_property
import json
import subprocess

from tools import (
    action_sites,
    clock_model,
    execute_ir,
    finite_plan,
    transition_memory,
    victory_slice,
)


def parser_context(ir, functions, roles):
    """Locate the single-action call and its continuation in the parser loop."""
    pairs = list(victory_slice.dispatchers(functions, roles))
    if len(pairs) != 1:
        raise ValueError("no unique action dispatcher")
    perform, action = pairs[0]
    context = clock_model.clock_context(ir, perform)
    if not context:
        raise ValueError("no unique clock context")
    caller, clock, defaults = context
    fn = functions[caller]
    sites = [
        e["pc"]
        for e in fn["effects"]
        if e["op"] == "call"
        and len(e["args"]) == 4
        and e["args"][0] == {"word": perform // 2}
        and e["args"][1].get("global", {}).get("slot") == action
        and [roles.get(v.get("global", {}).get("slot")) for v in e["args"][2:]]
        == ["direct", "indirect"]
    ]
    if len(sites) != 1:
        raise ValueError("no unique parser continuation")
    tests = {
        victory_slice.predicate(fn, pc, t)[0]
        for pc, t in fn["guards"].get(str(clock), [])
    }
    for e in fn["effects"]:
        if isinstance(e["op"], dict) and "result" in e["args"][0]:
            slot = e["op"].get("store_global")
            if f"global:{slot}" in tests:
                defaults[slot] = 1
    return perform, action, caller, sites[0], defaults


def direction_slots(functions, slots, verbs):
    """Find direction copies stored with the movement verb and direct operand."""
    action = {"store_global": slots["action"]}
    direct = {"store_global": slots["direct"]}
    for fn in functions.values():
        stores = {
            e["pc"]: e
            for e in fn["effects"]
            if isinstance(e["op"], dict) and "store_global" in e["op"]
        }
        starts = {
            pc
            for pc, e in stores.items()
            if e["op"] == action and e["args"][0].get("word") in verbs
        }
        if not starts:
            continue
        for pcs in fn["blocks"].values():
            if starts.isdisjoint(pcs):
                continue
            group = [stores[pc] for pc in pcs if pc in stores]
            refs = {
                e["args"][0]["ref"]
                for e in group
                if e["op"] == direct and "ref" in e["args"][0]
            }
            for e in group:
                if e["op"] != direct and e["args"][0].get("ref") in refs:
                    yield e["op"]["store_global"]


class Program(dict):
    """Lift previously unseen indirect targets resolved by the predicted path."""

    def __init__(self, functions, source):
        super().__init__((k, execute_ir.Routine(f)) for k, f in functions.items())
        self.source = source
        self.opaque = set()

    def __missing__(self, root):
        if not self.source or root in self.opaque:
            raise KeyError(root)
        solver, story, digest = self.source
        result = subprocess.run(
            [solver, story, "--ir", "--paths", f"--routine={root:x}"],
            capture_output=True,
            check=True,
        )
        ir = json.loads(result.stdout)
        if ir["story_sha256"] != digest:
            raise ValueError("indirect target story mismatch")
        self.opaque.update(map(int, ir["opaque"]))
        for key, fn in ir["functions"].items():
            if int(key) not in self:
                self[int(key)] = execute_ir.Routine(fn)
        if root not in self:
            raise KeyError(root)
        return self[root]


class Model:
    """Share routine plans across prompts, isolating each candidate binding."""

    def __init__(self, ir, fields, source=None):
        functions, _, roles = action_sites.handler_index(ir)
        self.fields = fields
        self.program = Program(functions, source)
        self.perform, slot, caller, site, self.defaults = parser_context(
            ir, functions, roles
        )
        self.resume = (caller, site, clock_model.dispatcher(ir))
        self.slots = {role: k for k, role in roles.items()}
        self.slots["action"] = slot
        self.verbs = defaultdict(set)
        for form in ir["grammar"]["forms"]:
            for t in form["templates"]:
                self.verbs[form["routine"], t["template"]].add(form["action"])
                if t["template"] == "go <direct>":
                    self.verbs[None, "<direction>"].add(form["action"])

        self.slots["directions"] = tuple(
            direction_slots(functions, self.slots, self.verbs[None, "<direction>"])
        )

    @cached_property
    def aliases(self):
        """Inventory names grouped by physical byte."""
        return transition_memory.aliases(self.fields)

    def predict(self, prompt, choices, rng=None):
        """Project each parser alternative onto its named fields."""
        for path, _ in self.branches(prompt, choices, rng):
            yield path

    def branches(self, prompt, choices, rng=None):
        """Return branch-specific effects for each lexical binding and action."""
        seen = set()
        for c in choices:
            for verb in sorted(self.verbs[c["routine"], c["template"]]):
                args = (verb, c["direction"] or c["direct"] or 0, c["indirect"] or 0)
                key = (c["actor"], args)
                if key not in seen:
                    seen.add(key)
                    yield self.specialize(prompt, c["actor"], args, rng)

    def execute(self, prompt, actor, args, rng=None):
        """Specialize the dispatcher and resume the parser after its object loop."""
        path, _ = self.specialize(prompt, actor, args, rng)
        return path

    def specialize(self, prompt, actor, args, rng=None):
        """Return the diagnostic path and a reusable relation only on completion."""
        memory = transition_memory.PathMemory(prompt, self.fields)
        execution, gap = self.dispatch(memory, actor, args, rng)
        stream = (
            (rng, execution.rng) if execution.trace.random and gap is None else None
        )
        effects = memory.assignments(stream)
        relation = None
        if gap is None:
            params = dict(
                zip(
                    ("action", "direct", "indirect", "actor"),
                    (*args, actor),
                    strict=True,
                )
            )
            relation = finite_plan.Relation(
                {
                    "guards": [(key, [v], True) for key, v in memory.inputs.items()],
                    "params": [
                        (key, [v], True) for key, v in params.items() if v is not None
                    ],
                    "effects": effects,
                }
            )
            memory = self.apply(relation, prompt, rng, params, memory)
        return {
            "actor": actor,
            "args": args,
            "gap": gap,
            "calls": execution.trace.calls,
            "events": execution.trace.events,
            "writes": execution.trace.writes,
            "values": transition_memory.values(memory, self.aliases, effects),
        }, relation

    def apply(self, relation, prompt, rng, params, expected):
        """Verify simultaneous assignments reproduce every byte of the SSA path."""
        state = transition_memory.entry(prompt, rng, relation.guards)
        effects = relation.forward(state, params)
        if effects is None:
            raise ValueError("specialization rejected its source")
        result = transition_memory.Memory(prompt, self.fields)
        for address, value in effects.items():
            if address < transition_memory.RNG:
                result.data[address] = value
        if result.data != expected.data:
            raise ValueError("incomplete SSA effects")
        return result

    def partition(self, prompt, actor, args, rng, vary):
        """Cover finite byte domains by splitting only inputs read along each path."""
        domains = self.byte_domains(prompt, vary)
        sample = bytearray(prompt)
        pending = [{}]
        while pending:
            fixed = pending.pop()
            for at, values in domains.items():
                sample[at] = fixed.get(at, values[0])
            path, relation = self.specialize(sample, actor, args, rng)
            if relation is None:
                raise NotImplementedError(path["gap"])
            for at in relation.guards:
                if at in domains and at not in fixed:
                    for value in domains[at][1:]:
                        pending.append({**fixed, at: value})
                    fixed[at] = sample[at]
            yield relation

    @staticmethod
    def byte_domains(prompt, vary):
        """Check finite domains against the writable region of a fixed story."""
        limit = int.from_bytes(prompt[14:16], "big")
        domains = {k: tuple(dict.fromkeys(v)) for k, v in vary.items()}
        for at, values in domains.items():
            if (
                not 64 <= at < limit
                or not values
                or any(not 0 <= v < 256 for v in values)
            ):
                raise ValueError(f"invalid dynamic byte domain at {at}")
        return domains

    def dispatch(self, memory, actor, args, rng):
        """Run the action and clock through a single shared memory interface."""
        execution = execute_ir.Execution(self.program, memory)
        execution.clock = self.resume[2]
        execution.rng = list(rng) if rng is not None else None
        self.bind(memory, actor, args)
        gap = None
        try:
            result = execution.call(self.perform, args)
            root, site, _ = self.resume
            caller = self.program[root]
            execution.path(
                root,
                {("result", site): result},
                *caller.continuation(site),
                stop=caller.fn["entry"],
            )
        except (NotImplementedError, RecursionError) as exc:
            gap = str(exc)
        return execution, gap

    def bind(self, memory, actor, args):
        """Set inferred parser slots before the single-action call."""
        for slot in self.slots["directions"]:
            memory.write(
                f"global:{slot}",
                args[1] if args[0] in self.verbs[None, "<direction>"] else 0,
            )
        for slot, value in self.defaults.items():
            memory.write(f"global:{slot}", value)
        for role, value in zip(
            ("action", "direct", "indirect", "actor"), (*args, actor), strict=True
        ):
            if role in self.slots and value is not None:
                memory.write(f"global:{self.slots[role]}", value)

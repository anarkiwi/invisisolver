"""Compose one parsed action and its end-of-turn routines on shared SSA state."""

from collections import defaultdict
import json
import subprocess

from tools import (
    action_sites,
    clock_model,
    execute_ir,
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

    def predict(self, prompt, choices, rng=None):
        """Return branch-specific effects for each lexical binding and action."""
        seen = set()
        for c in choices:
            for verb in sorted(self.verbs[c["routine"], c["template"]]):
                args = (verb, c["direction"] or c["direct"] or 0, c["indirect"] or 0)
                key = (c["actor"], args)
                if key not in seen:
                    seen.add(key)
                    yield self.execute(prompt, c["actor"], args, rng)

    def execute(self, prompt, actor, args, rng=None):
        """Specialize the dispatcher and resume the parser after its object loop."""
        memory = transition_memory.Memory(prompt, self.fields)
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
        return {
            "actor": actor,
            "args": args,
            "gap": gap,
            "calls": execution.trace.calls,
            "events": execution.trace.events,
            "writes": execution.trace.writes,
            "values": {key: memory.read(key) for key in sorted(memory.changed)},
        }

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

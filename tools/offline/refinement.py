"""Refine a random-gated command using the V3 draw stream and the observed callback."""

from collections import defaultdict
from dataclasses import dataclass, replace
import json
from operator import add, sub
import re
import subprocess
from typing import NamedTuple

import z3
from tqdm import tqdm

from .effects import ROOM
from .state import wide


def random_sites(ir):
    """Index callee writes by random draw PCs guarding their invocation."""
    draws = defaultdict(set)
    for body in ir["routines"]:
        ops = {i["pc"]: i for i in body["instructions"]}
        for call in ops.values():
            if call["op"] != "call":
                continue
            observed = {
                arg["result"]
                for guard in call.get("guards", ())
                for group in ops[guard["pc"]].get("origins", ())
                for arg in group
                if ops.get(arg.get("result"), {}).get("op") == "random"
            }
            if observed:
                for target in call["call"]["targets"] or ():
                    draws[target].update(observed)
    return {
        op["pc"]: sorted(draws[body["id"]])
        for body in ir["routines"]
        if body["id"] in draws
        for op in body["instructions"]
    }


def _audit(args, prefix, pcs):
    commands = args.output / "prefix.txt"
    commands.write_text("".join(a.text + "\n" for a in prefix), encoding="utf-8")
    watch = "--watch=" + ",".join(f"{pc:x}" for pc in pcs)
    result = subprocess.run(
        [args.solver, args.story, "--audit", args.ir, commands, str(args.seed), watch],
        capture_output=True,
        check=True,
    )
    return json.loads(result.stdout)["coverage"]


def idle_action(ir, action):
    """Bind an output-only nullary handler."""
    bodies = {r["id"]: r["instructions"] for r in ir["routines"]}
    for form in ir["syntax"]["alternatives"]:
        body = bodies.get(form["handler"]["address"], [])
        if (
            form["arity"] == 0
            and form["aliases"]
            and len(body) == 1
            and body[0]["op"] == "print_ret"
        ):
            return replace(
                action,
                text=form["aliases"][0]["text"],
                pc=body[0]["pc"],
                effect=(ROOM, action.source),
                extra=(),
                omissions=("idle",),
            )
    raise ValueError("no nullary, output-only action")


class _Unsupported(ValueError):
    """The draw projection cannot account for this path."""


def _read(arg, local):
    value = (
        local.get(arg["variable"])
        if "variable" in arg
        else arg.get("small", arg.get("large"))
    )
    if value is None:
        raise _Unsupported("unresolved operand")
    return value


def _test(op, args, local, parents):
    x, *other = args
    if op == "dec_chk":
        if local.get(x) is None:
            raise _Unsupported("unknown decrement")
        local[x] -= 1
        return local[x] < other[0]
    if op == "jin":
        if x not in parents:
            raise _Unsupported("unknown containment")
        return parents[x] == other[0]
    if op == "je":
        return z3.Or([x == v for v in other])
    if op == "jg":
        return x > other[0]
    if op == "jl":
        return x < other[0]
    if op == "jz":
        return x == 0
    raise _Unsupported(f"unsupported random path test {op}")


def _divide(numerator, denominator):
    """Z-machine division truncates toward zero."""
    if not isinstance(denominator, int) or denominator <= 0:
        raise _Unsupported("expected positive constant divisor")
    if isinstance(numerator, int):
        return abs(numerator) // denominator * (-1 if numerator < 0 else 1)
    return z3.If(numerator < 0, -((-numerator) / denominator), numerator / denominator)


@dataclass
class _Context:
    """Bindings shared by a command and the callback invoked after it."""

    registers: dict
    parents: dict
    unsafe: set
    queued: set


@dataclass
class _Path:
    """A path through one routine with one changing numeric property."""

    local: dict
    value: object
    guard: object = True
    draws: int = 0

    def update(self, ins, stream, pos, field):
        """Lift numeric updates. Text and queue results cannot supply numeric operands."""
        op, dest = ins["op"], ins["store"]
        if op in ("print", "print_obj", "print_paddr", "new_line", "jump", "storew"):
            return
        if op in ("call", "loadw"):
            self.local[dest] = None
            return
        args = [_read(a, self.local) for a in ins["operands"]]
        if op == "random":
            if not isinstance(args[0], int) or not 0 < args[0] < 32768:
                raise _Unsupported("unsupported draw range")
            self.local[dest] = stream(pos + self.draws) % args[0] + 1
            self.draws += 1
        elif op in ("get_prop", "put_prop"):
            if (
                not all(isinstance(x, int) for x in args[:2])
                or tuple(args[:2]) != field
            ):
                raise _Unsupported("multiple properties")
            if op == "get_prop":
                self.local[dest] = self.value
            else:
                self.value = args[2]
        elif op == "store":
            self.local[args[0]] = args[1]
        elif op in ("sub", "add", "div"):
            self.local[dest] = {"sub": sub, "add": add, "div": _divide}[op](*args)
        else:
            raise _Unsupported(f"unsupported instruction {op}")

    def branches(self, ins, parents):
        """Emit both satisfiable arms in instruction order."""
        args = [_read(a, self.local) for a in ins["operands"]]
        outcome = _test(ins["op"], args, self.local, parents)
        branch = ins["branch"]
        for truth, dest in (
            (branch["when"], branch["to"]),
            (not branch["when"], ins["next"]),
        ):
            condition = z3.simplify(z3.And(self.guard, outcome == truth))
            if not z3.is_false(condition):
                yield dest, replace(self, local=self.local.copy(), guard=condition)


@dataclass
class _Routine:
    ops: dict
    context: _Context
    field: tuple
    initial: int
    target: int | None

    def paths(self, stream, pos, value):
        """Enumerate acyclic paths up to return, a forbidden call or the target."""
        todo = [(min(self.ops), _Path(self.context.registers.copy(), value), set())]
        while todo:
            pc, path, seen = todo.pop()
            if pc in seen:
                raise _Unsupported("cyclic random path")
            ins = self.ops.get(pc, {})
            op = ins.get("op", pc)
            if op in ("rtrue", "rfalse", "ret", "print_ret", "ret_popped"):
                yield path, False
                continue
            if op == "call":
                callees = ins["call"]["targets"]
                if not callees or len(callees) != 1:
                    raise _Unsupported("unresolved call")
                if callees[0] in self.context.unsafe:
                    continue
                if callees[0] == self.target:
                    yield path, True
                    continue
            if not ins or (op in ("call", "storew") and pc not in self.context.queued):
                raise _Unsupported("unmodeled side effect")
            if ins.get("branch"):
                for dest, arm in path.branches(ins, self.context.parents):
                    todo.append((dest, arm, seen | {pc}))
            else:
                path.update(ins, stream, pos, self.field)
                if len(ins["successors"]) != 1:
                    raise _Unsupported("unresolved successor")
                todo.append((ins["successors"][0], path, seen | {pc}))


def _routine(ir, ops, context, target=None):
    loads = [op for op in ops.values() if op["op"] == "get_prop"]
    if len(loads) != 1:
        raise _Unsupported("expected one property load")
    field = tuple(_read(a, context.registers) for a in loads[0]["operands"])
    data = [
        p["data"]
        for o in ir["objects"]
        if o["id"] == field[0]
        for p in o["properties"]
        if p["id"] == field[1]
    ]
    if len(data) != 1 or len(data[0]) not in (1, 2):
        raise _Unsupported("expected a numeric property")
    return _Routine(ops, context, field, int.from_bytes(data[0], "big"), target)


def _observed(args, opmap, plan, index, sites):
    owners = {pc: r for r, body in opmap.items() for pc in body}
    draws = [
        pc for body in opmap.values() for pc, op in body.items() if op["op"] == "random"
    ]
    candidates = sites.get(plan[index].pc, ())
    active = {owners.get(pc) for pc in candidates}
    if (
        plan[index].pc not in owners
        or len(active) != 1
        or not set(candidates).issubset(draws)
    ):
        raise _Unsupported("ambiguous command")
    start = _audit(args, plan[:index], draws)
    end = _audit(args, plan[: index + 1], draws)
    seen = {
        pc
        for pc in draws
        if end["watched"][f"{pc:x}"]["visits"] > start["watched"][f"{pc:x}"]["visits"]
    }
    callbacks = {owners[pc] for pc in seen} - active
    if not seen.intersection(candidates) or len(callbacks) != 1:
        raise _Unsupported("ambiguous callback")
    return (
        opmap[active.pop()],
        opmap[callbacks.pop()],
        owners[plan[index].pc],
        start["random"],
    )


def _context(ir, world, prefix, event, ending):
    state = world.initial.copy()
    for action in prefix:
        state.update(action.writes)
    parents = {k[1]: v for k, v in state.items() if k[0] == "parent"}
    registers = {k[1]: v for k, v in state.items() if k[0] == "global"}
    registers[16] = event.source
    subjects = [k[1] for k, _ in event.writes if k[0] == "property"]
    if len(subjects) != 1:
        raise _Unsupported("unresolved subject")
    registers.update(
        {var: subjects[0] for var, role in world.bindings.items() if role == "direct"}
    )
    queued = set()
    for queue in ir.get("effect_paths", {}).get("queues", ()):
        for reg in queue["registrations"]:
            queued.add(reg["pc"])
            queued.update(w["pc"] for w in reg["writes"])
    return _Context(registers, parents, _unsafe(ir, ending), queued)


def _unsafe(ir, ending):
    never = json.loads(ending.read_text(encoding="utf-8")).get("never")
    loss = re.fullmatch(r"global:(\d+)>0", never) if isinstance(never, str) else None
    if not loss or int(loss[1]) >= 240:
        raise _Unsupported("unresolved loss counter")
    counter = int(loss[1]) + 16
    return {
        r["id"]
        for r in ir["routines"]
        if any(
            i["op"] == "inc"
            and i["operands"] in ([{"small": counter}], [{"large": counter}])
            for i in r["instructions"]
        )
    }


class _Attempt(NamedTuple):
    act: z3.BoolRef
    done: z3.BoolRef
    mid: z3.ArithRef
    left: z3.ArithRef
    condition: z3.BoolRef


def _attempt(actor, stream, state, step):
    position, left, _ = state
    act, done = z3.Bools(f"attempt{step} done{step}")
    mid, newleft = z3.Ints(f"mid{step} left{step}")
    paths = list(actor.paths(stream, position, left))
    paths.append((_Path({}, left), False))
    constraint = z3.Or(
        [
            z3.And(
                act == (p.draws != 0),
                p.guard,
                mid == position + p.draws,
                newleft == p.value,
                done == win,
            )
            for p, win in paths
        ]
    )
    return _Attempt(act, done, mid, newleft, constraint)


def _tick(clock, stream, attempt, right, step):
    mid = attempt.mid
    newpos, newright = z3.Ints(f"pos{step} right{step}")
    constraint = z3.Or(
        [
            z3.And(p.guard, newpos == mid + p.draws, newright == p.value)
            for p, _ in clock.paths(stream, mid, right)
        ]
    )
    return (newpos, attempt.left, newright), constraint


def _stream(seed, skip):
    state = wide(seed)
    while True:
        state = z3.simplify(state * 22695477 + 1)
        if skip:
            skip -= 1
        else:
            yield (state.as_long() >> 16) & 32767


def _solve(actor, clock, values, bound):
    solver = z3.Solver()
    stream = z3.Function("stream", z3.IntSort(), z3.IntSort())
    count = sum(
        op["op"] == "random" for body in (actor, clock) for op in body.ops.values()
    )
    state = tuple(map(z3.IntVal, (0, actor.initial, clock.initial)))
    options = []
    for step in tqdm(range(bound + 1), desc="Z3 random schedule", unit="turn"):
        for offset in range(count):
            solver.add(stream(step * count + offset) == next(values))
        attempt = _attempt(actor, stream, state, step)
        solver.add(attempt.condition)
        if solver.check(attempt.done) == z3.sat:
            model = solver.model()
            return [z3.is_true(model.eval(b)) for b in options], model.eval(
                state[2]
            ).as_long() - clock.initial
        options.append(attempt.act)
        solver.add(z3.Not(attempt.done))
        state, condition = _tick(clock, stream, attempt, state[2], step)
        solver.add(condition)
        if solver.check() != z3.sat:
            break
    return None


def schedule(
    args, ir, world, plan, index, sites
):  # pylint: disable=too-many-arguments,too-many-positional-arguments
    """Use the matched IR trace to identify a command and its recurring event."""
    event = plan[index]
    opmap = {r["id"]: {i["pc"]: i for i in r["instructions"]} for r in ir["routines"]}
    try:
        actor, clock, target, skip = _observed(args, opmap, plan, index, sites)
        context = _context(ir, world, plan[:index], event, args.ending)
        actor = _routine(ir, actor, context, target)
        clock = _routine(ir, clock, context)
        if actor.field == clock.field or ("property", *actor.field) not in dict(
            event.writes
        ):
            return []
        limit = world.initial.get(("limit",))
        if limit and clock.field != (limit.holder, limit.attribute):
            return []
        result = _solve(
            actor,
            clock,
            _stream(args.seed, skip),
            args.turns - len(plan),
        )
    except _Unsupported:
        return []
    if result is None:
        return []
    return _materialize(ir, world, event, sites[event.pc][0], result)


def _materialize(ir, world, event, draw_pc, result):
    choices, change = result
    idle = idle_action(ir, event)
    miss = replace(
        event,
        pc=draw_pc,
        effect=(ROOM, event.source),
        extra=(),
        omissions=("random",),
    )
    if limit := world.initial.get(("limit",)):
        world.remaining_capacity = limit.maximum + limit.multiplier * change
    return [miss if attempt else idle for attempt in choices]

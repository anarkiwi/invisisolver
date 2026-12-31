"""Compile recovered V3 instructions to backward bounded reachability in Z3."""

from copy import copy

import z3
from tqdm import tqdm

from . import objects, writes
from .state import Machine, arithmetic, extend, predicate, state, update, wide, word


def _select(index, choices):
    """Guard recursive branches with a balanced unsigned switch on numeric keys."""

    def tree(pairs):
        if not pairs:
            return z3.BoolVal(False)
        if len(pairs) == 1:
            key, value = pairs[0]
            return z3.If(index == key, value, False)
        mid = len(pairs) // 2
        return z3.If(z3.ULT(index, pairs[mid][0]), tree(pairs[:mid]), tree(pairs[mid:]))

    return tree(sorted(choices.items()))


def _transition(vm, op, args):
    if op in ("je", "jz", "jl", "jg", "test"):
        return None, predicate(op, args)
    if op in (
        "add",
        "sub",
        "mul",
        "div",
        "mod",
        "and",
        "or",
        "loadb",
        "loadw",
        "load",
        "random",
    ):
        return arithmetic(vm, op, args), None
    if op in ("inc", "dec", "inc_chk", "dec_chk", "store", "storeb", "storew", "push"):
        return None, update(vm, op, args)
    if op in objects.OPS:
        return objects.lower(vm, op, args)
    if op in (
        "print",
        "print_addr",
        "print_char",
        "print_num",
        "print_obj",
        "print_paddr",
        "new_line",
        "nop",
    ):
        return None, None
    raise ValueError(f"unsupported V3 instruction {op}")


def _tokens():
    sort = z3.Datatype("Tokens")
    sort.declare("end")
    sort.declare("cons", ("token", z3.BitVecSort(16)), ("tail", sort))
    return sort.create()


def _dictionary(ir):
    """Only words that the V3 line reader can return as one token."""
    data = ir["initial_memory"]["bytes"]
    table = data[8] * 256 + data[9]
    separators = set(data[table + 1 : table + 1 + data[table]])
    for entry in ir["dictionary"]:
        text = entry["text"]
        if not text or not text.isascii() or not text.isprintable():
            continue
        if " " in text or text.lower() != text:
            continue
        if len(text) > 1 and not separators.isdisjoint(text.encode("ascii")):
            continue
        yield entry["address"], text


def _ending(ir, ending):
    if ending.keys() - {"version", "story_sha256", "win", "never"}:
        raise ValueError("only the ending and forbidden state are accepted")
    if ending["win"].keys() != {"all"}:
        raise ValueError("expected a conjunction of score and PC")
    terms = ending["win"]["all"]
    conditions = dict(a.split("=") for a in terms)
    if len(terms) != 2 or set(conditions) != {"pc", "score"}:
        raise ValueError("expected score and PC")
    score = int(conditions["score"])
    if ir["initial_memory"]["bytes"][1] & 2 or not -32768 <= score <= 32767:
        raise ValueError("expected a V3 signed score")
    return int(conditions["pc"], 16), score


class Program:  # pylint: disable=too-many-instance-attributes
    """A predicate at each PC describes the states with a finite path to the ending."""

    def __init__(self, ir, ending, seed):
        if ir["version"] != 3 or ending["story_sha256"] != ir["story"]["sha256"]:
            raise ValueError("expected matching V3 IR and ending")
        if "initial_memory" not in ir:
            raise ValueError("regenerate IR with --initial-memory")
        self.ir = ir
        self.seed = max(1, seed)
        self.state = state()
        self.tokens = _tokens()
        self.trace = z3.Const("commands", self.tokens)
        self.fuel = z3.BitVec("remaining", 32)
        self.params = (*self.state, self.trace, self.fuel)
        self.sites = {}
        self.table_writes = {}
        self.definitions = {}
        self.bodies = []
        self.resumes = set()
        self.tail = self.tokens.tail(self.trace)
        self.boot = None
        self.stats = {}
        self.enter = self._relation("enter", 32, 16)
        self.resume = self._relation("resume", 32)
        self.line = self._relation("line", 32, 16, 16, 16, 16)
        self.previous = z3.Function(
            "previous", self.state[0].sort(), z3.BitVecSort(32), z3.BitVecSort(16)
        )
        self.safe = self._safe(ending.get("never"))
        self.target, self.score = _ending(ir, ending)
        self.words = dict(_dictionary(ir))
        self.excluded = set()
        self.entries = {r["id"]: r for r in ir["routines"]}

    def _define(self, function, parameters, body):
        self.definitions[function] = (parameters, body)
        z3.RecAddDefinition(function, parameters, body)

    def _relation(self, name, *widths):
        sorts = [z3.BitVecSort(w) for w in widths] + [t.sort() for t in self.params]
        return z3.RecFunction(
            z3.FreshConst(z3.BoolSort(), name).decl().name(), *sorts, z3.BoolSort()
        )

    def variable(self, name, width):
        """A symbolic predecessor is constrained by its parent and sibling links."""
        if (name, width) != ("predecessor", 16):
            raise ValueError(name)
        return self.previous(self.state[0], self.fuel)

    def _safe(self, never):
        if not never:
            return z3.BoolVal(True)
        if (
            not isinstance(never, str)
            or not never.startswith("global:")
            or ">" not in never
        ):
            raise ValueError("unsupported forbidden state")
        slot, bound = map(int, never[7:].split(">"))
        if not 0 <= slot < 240 or not -32768 <= bound <= 32767:
            raise ValueError("invalid forbidden global")
        return Machine(self).read(slot + 16) <= word(bound)

    def can(self, pc, *fields):
        """Specialize each program point and join only genuine dynamic continuations."""
        if not isinstance(pc, int):
            return self.resume(pc, *fields)
        if pc not in self.sites:
            self.sites[pc] = self._relation(f"pc_{pc}")
        return self.sites[pc](*fields)

    def _edge(self, vm, successor, *guards):
        self.bodies.append(
            z3.If(
                z3.And(self.safe, self.fuel != 0, *vm.guards, *guards), successor, False
            )
        )

    def _goto(self, vm, dest, *guards):
        if isinstance(dest, str):
            vm = copy(vm)
            vm.guards = vm.guards.copy()
            dest = vm.leave(word(int(dest == "rtrue")))
        self._edge(vm, self.can(dest, *vm.fields(), self.trace, self.fuel - 1), *guards)

    def _call(self, ins, vm, target, *args):
        if not z3.is_bv_value(target) or target.as_long() == 0:
            null = copy(vm)
            null.guards = vm.guards.copy()
            null.write(ins["store"], word(0), True)
            self._goto(null, ins["next"], target == 0)
        vm.call(ins, args)
        if z3.is_bv_value(target):
            body = self.entries.get(2 * target.as_long())
            if body:
                vm.defaults(body["locals"], word(len(args)))
                self._goto(vm, body["entry"])
            return
        invoke = self.enter(
            extend(target) * 2, len(args), *vm.fields(), self.trace, self.fuel - 1
        )
        self._edge(vm, invoke, target != 0)

    def _read(self, ins, vm, text, parse):
        successor = self.line(
            ins["next"], text, parse, 1, 0, *vm.fields(), self.trace, self.fuel - 1
        )
        self._edge(vm, successor)

    def _return(self, vm, op, args):
        if op == "ret_popped":
            value = vm.read(0, True)
        else:
            value = args[0] if op == "ret" else word(int(op != "rfalse"))
        self._goto(vm, vm.leave(value))

    def _instruction(self, ins):
        vm = Machine(self)
        op = ins["op"]
        site = self.table_writes.get(ins["pc"])
        destination = writes.address(site, vm.address_source) if site else None
        args = [vm.operand(a) for a in ins["operands"]]
        if site:
            store = vm.set_word if site["width"] == 2 else vm.set_byte
            store(destination, args[2])
            self._goto(vm, ins["next"])
            return
        if op in ("sread", "call"):
            self.resumes.add(ins["next"])
        if op in (
            "quit",
            "restart",
            "save",
            "restore",
            "input_stream",
            "output_stream",
            "verify",
        ):
            self.excluded.add(op)
            return
        if op == "call":
            self._call(ins, vm, *args)
        elif op == "sread":
            self._read(ins, vm, *args)
        elif op == "jump":
            (dest,) = ins["successors"]
            self._goto(vm, dest)
        elif op in ("ret", "ret_popped", "rtrue", "rfalse", "print_ret"):
            self._return(vm, op, args)
        else:
            result, condition = _transition(vm, op, args)
            if result is not None:
                vm.write(ins["store"], result, True)
            if condition is None:
                self._goto(vm, ins["next"])
            else:
                branch = ins["branch"]
                taken = condition if branch["when"] else z3.Not(condition)
                self._goto(vm, branch["to"], taken)
                self._goto(vm, ins["next"], z3.Not(taken))

    def _dispatch(self):
        arity = z3.BitVec("arity", 16)
        pc = z3.BitVec("destination", 32)
        choices = {}
        for body in self.ir["routines"]:
            vm = Machine(self)
            vm.defaults(body["locals"], arity)
            choices[body["id"]] = self.can(
                body["entry"], *vm.fields(), self.trace, self.fuel
            )
        self._define(self.enter, (pc, arity, *self.params), _select(pc, choices))
        self._define(
            self.resume,
            (pc, *self.params),
            _select(pc, {n: self.can(n, *self.params) for n in self.resumes}),
        )

    def _input(self):
        pc = z3.BitVec("continuation", 32)
        text, parse, pos, count = z3.BitVecs("text parse pos count", 16)
        params = (pc, text, parse, pos, count)
        vm = Machine(self)
        vm.set_byte(text + pos, word(0))
        vm.set_byte(parse + 1, count)
        current = self.tokens.token(self.trace)
        cases = {
            0: z3.And(*vm.guards, self.resume(pc, *vm.fields(), self.tail, self.fuel))
        }
        for address, token in self.words.items():
            cases[address] = self._word(params, token)
        self._define(
            self.line,
            (*params, *self.params),
            z3.If(self.tokens.is_cons(self.trace), _select(current, cases), False),
        )

    def _word(self, params, token):
        address = self.tokens.token(self.trace)
        pc, text, parse, pos, count = params
        vm = Machine(self)
        start = z3.If(count == 0, pos, pos + 1)
        end = start + len(token)
        vm.require(z3.ULT(end, vm.byte(text) + 1))
        vm.require(z3.ULT(count, vm.byte(parse)))
        vm.set_byte(text + pos, word(32))
        for offset, char in enumerate(token):
            vm.set_byte(text + start + offset, word(ord(char)))
        entry = parse + 2 + 4 * count
        vm.set_word(entry, address)
        vm.set_byte(entry + 2, word(len(token)))
        vm.set_byte(entry + 3, start)
        return z3.And(
            *vm.guards,
            self.line(
                pc, text, parse, end, count + 1, *vm.fields(), self.tail, self.fuel
            ),
        )

    def _boot(self):
        image = self.ir["initial_memory"]
        data = bytearray(image["bytes"])
        data[1] = (data[1] & ~0x50) | 0x20
        data[0x32:0x34] = b"\x01\x01"
        mem = z3.K(z3.BitVecSort(16), z3.BitVecVal(0, 8))
        for addr, value in enumerate(data):
            if value:
                mem = z3.Store(mem, addr, value)
        stack = z3.K(z3.BitVecSort(32), wide(0))
        return self.can(
            image["initial_pc"],
            mem,
            stack,
            0,
            15,
            self.seed,
            0,
            0,
            self.trace,
            self.fuel,
        )

    def compile(self):
        """Emit mutually recursive weakest preconditions over the recovered instructions."""
        if "table_writes" in self.ir.get("dependencies", {}) or self.ir.get(
            "schema", []
        ) >= [1, 8]:
            self.table_writes = {
                site["pc"]: site for site, _, _ in writes.verified_sites(self.ir)
            }
        defined = set()
        for body in tqdm(
            self.ir["routines"], unit="routine", desc="Compiling Z3 preconditions"
        ):
            for ins in body["instructions"]:
                pc = ins["pc"]
                if pc in defined:
                    continue
                defined.add(pc)
                self.bodies = []
                if pc == self.target:
                    self.bodies.append(
                        z3.And(
                            self.safe,
                            Machine(self).read(17) == word(self.score),
                            self.tokens.is_end(self.trace),
                        )
                    )
                self._instruction(ins)
                self.can(pc, *self.params)
                self._define(self.sites[pc], self.params, z3.Or(self.bodies))
        if self.target not in defined:
            raise ValueError("terminal PC missing from disassembly")
        self._dispatch()
        self._input()
        self.boot = self._boot()
        for pc in self.sites.keys() - defined:
            self._define(self.sites[pc], self.params, z3.BoolVal(False))

    def _reduce(self, steps):
        """Partially evaluate ground transitions until the input or control is symbolic."""
        term = z3.substitute(self.boot, (self.fuel, wide(steps)))
        with tqdm(desc="Reducing ground Z3 terms", unit="term") as progress:
            while term.decl() in self.definitions and term.decl() != self.line:
                params, body = self.definitions[term.decl()]
                term = z3.simplify(z3.substitute(body, *zip(params, term.children())))
                progress.update()
            return term, progress.n

    def prompt_memory(self, steps):
        """Materialize the ground memory image at the first line read."""
        term, _ = self._reduce(steps)
        if term.decl() != self.line:
            raise ValueError("could not reduce boot to a line prompt")
        image = bytearray(len(self.ir["initial_memory"]["bytes"]))
        memory = term.arg(5)
        seen = set()
        while z3.is_store(memory):
            address = memory.arg(1).as_long()
            if address not in seen:
                image[address] = memory.arg(2).as_long()
                seen.add(address)
            memory = memory.arg(0)
        if not z3.is_const_array(memory) or memory.arg(0).as_long():
            raise ValueError("expected ground stores over zeroed memory")
        return image

    def query(self, timeout, steps):
        """Only Z3 selects input words and control flow."""
        solver = z3.Solver()
        solver.set(timeout=timeout)
        term, reduced = self._reduce(steps)
        solver.add(term)
        outcome = solver.check()
        self.stats = {"reduced": reduced, **dict(list(solver.statistics()))}
        if outcome == z3.unknown:
            return {"status": "unknown", "reason": solver.reason_unknown()}
        if outcome == z3.unsat:
            return {"status": "unsat"}
        node = solver.model().eval(self.trace)
        lines = []
        line = []
        while node.decl() == self.tokens.cons:
            token = node.arg(0).as_long()
            if token:
                line.append(self.words[token])
            else:
                lines.append(" ".join(line))
                line = []
            node = node.arg(1)
        if not node.eq(self.tokens.end) or line:
            raise ValueError("incomplete input witness")
        return {"status": "sat", "inputs": lines}

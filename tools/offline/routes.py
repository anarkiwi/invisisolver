"""Project V3 exit readers and successful destination routines onto room moves."""

from dataclasses import dataclass, replace

from tqdm import tqdm


@dataclass(frozen=True)
class Route:
    """One exit path. Partial paths omit unresolved routine tests or writes."""

    source: int
    target: int
    word: str
    pc: int
    guards: tuple[tuple[tuple, int, bool], ...] = ()
    effects: tuple[tuple[tuple, int], ...] = ()
    partial: bool = False


def _operand(arg):
    if arg.get("variable", 0) >= 16:
        return ("global", arg["variable"])
    return arg.get("small", arg.get("large"))


def _arm(ins, truth):
    branch = ins["branch"]
    return branch["to"] if branch["when"] == truth else ins["next"]


def _child_count(body):
    """Prove both returns and the entire unfiltered child/sibling loop."""
    ops = {i["pc"]: i for i in body["instructions"]}
    child = ops.get(body["entry"], {})
    cursor = child.get("store") or 0
    if (
        child.get("op") != "get_child"
        or child["operands"] != [{"variable": 1}]
        or not 0 < cursor <= len(body["locals"])
    ):
        return False
    step = ops.get(_arm(child, True), {})
    if step.get("op") != "inc":
        return False
    count = _operand(step["operands"][0])
    defaults = body["locals"]
    if (
        not isinstance(count, int)
        or not 1 < count <= len(defaults)
        or count == cursor
        or defaults[count - 1]
    ):
        return False
    sibling = ops.get(step["next"], {})
    if (
        sibling.get("op") != "get_sibling"
        or sibling["operands"] != [{"variable": cursor}]
        or sibling["store"] != cursor
        or _arm(sibling, True) != step["pc"]
    ):
        return False
    return all(
        end.get("op") == "ret" and end["operands"] == [{"variable": count}]
        for read in (child, sibling)
        for end in [ops.get(_arm(read, False), {})]
    )


def _counts(ops, bodies):
    for ins in ops.values():
        match ins.get("call"):
            case {"targets": [routine], "arguments": [arg]} if routine in bodies:
                holder = _operand(arg)
                if (
                    isinstance(holder, int)
                    and 0 < holder <= 255
                    and ins["store"] < 16
                    and _child_count(bodies[routine])
                ):
                    yield ins["pc"], holder


def _test(op, args, positive):
    match op, args:
        case "jl", [("count", holder), int() as bound] if bound < 32768:
            return ("count_lt", holder, bound), int(positive), True
        case "test_attr", [int() as obj, int() as bit]:
            return ("flag", obj, bit), int(positive), True
        case "jin", [int() as obj, int() as parent]:
            return ("parent", obj), parent, positive
        case "jz", [tuple() as key]:
            return key, 0, positive
        case "je", [tuple() as key, int() as value] | [int() as value, tuple() as key]:
            return key, value, positive
    return None


def _assume(route, test):
    if test is None:
        return replace(route, partial=True)
    key, value, positive = test
    for written, current in route.effects:
        if key[0] == "count_lt" and written[0] == "parent":
            return replace(route, partial=True)
        if written == key:
            return route if (current == value) == positive else None
    for required, current, equal in route.guards:
        if required != key:
            continue
        if current == value:
            return route if equal == positive else None
        if positive and equal:
            return None
    return replace(route, guards=(*route.guards, test))


def _change(op, args):
    match op, args:
        case "set_attr" | "clear_attr", [int() as obj, int() as bit]:
            return ("flag", obj, bit), int(op == "set_attr")
        case "insert_obj", [int() as obj, int() as parent]:
            return ("parent", obj), parent
        case "remove_obj", [int() as obj]:
            return ("parent", obj), 0
        case "store", [int() as var, int() as value] if 16 <= var <= 255:
            return ("global", var), value
    return None


def _steps(path, ins, counts):
    op = ins["op"]
    args = [_operand(a) for a in ins["operands"]]
    if op == "jump":
        yield ins["successors"][0], path
        return
    branch = ins.get("branch")
    if branch and branch["to"] != ins["next"]:
        match ins.get("origins"):
            case [[{"result": call}], _] if op == "jl" and call in counts:
                args[0] = ("count", counts[call])
        for truth in (False, True):
            if feasible := _assume(path, _test(op, args, truth)):
                yield _arm(ins, truth), feasible
        return
    if change := _change(op, args):
        effects = dict(path.effects)
        key, value = change
        effects[key] = value
        path = replace(path, effects=tuple(effects.items()))
    elif not (
        ins["pc"] in counts
        or (op == "get_child" and ins["store"] < 16)
        or op in ("print", "print_paddr", "new_line", "nop")
    ):
        path = replace(path, partial=True)
    yield ins["next"], path


def _destinations(path, result, returns):
    if isinstance(result, int):
        if result:
            yield replace(path, target=result)
        return
    for target in returns:
        test = (result, target, True) if result else None
        if target and (option := _assume(path, test)):
            yield replace(option, target=target)


def _routine(route, body, returns, bodies):
    """Split joined paths so writes belong only to branches that executed them."""
    ops = {i["pc"]: i for i in body.get("instructions", [])}
    counts = dict(_counts(ops, bodies))
    pending = [(body.get("entry"), route)]
    seen = set()
    while pending:
        pc, path = point = pending.pop()
        if point in seen:
            continue
        seen.add(point)
        ins = ops.get(pc)
        op = ins["op"] if ins else pc
        if op in ("rfalse", "quit", "restart"):
            continue
        if op in ("rtrue", "print_ret"):
            yield replace(path, target=1)
        elif ins and op not in ("ret", "ret_popped"):
            pending.extend(_steps(path, ins, counts))
        else:
            result = _operand(ins["operands"][0]) if op == "ret" else None
            yield from _destinations(path, result, returns)


def routes(ir):
    """Yield directional exits. Global numbers are raw V3 variable numbers."""
    if ir["version"] != 3:
        raise ValueError("expected V3 exits")
    bodies = {body["id"]: body for body in ir["routines"]}
    words = {
        d["number"]: min(d["words"], key=len)
        for d in ir["exits"]["directions"]
        if d["words"]
    }
    for edge in tqdm(ir["exits"]["exits"], desc="Projecting exits", unit="exit"):
        if edge["direction"] not in words:
            continue
        move = Route(
            edge["object"],
            edge.get("to") or 0,
            words[edge["direction"]],
            edge["reader"],
        )
        match edge["kind"]:
            case "to":
                yield move
            case "attribute":
                gate = edge["attribute"]
                key = ("flag", gate["object"], gate["number"])
                yield replace(move, guards=((key, int(gate["set"]), True),))
            case "global":
                yield replace(move, guards=((("global", edge["global"]), 0, False),))
            case "routine":
                body = bodies.get(edge["routine"], {})
                yield from dict.fromkeys(
                    _routine(move, body, edge.get("returns") or (), bodies)
                )

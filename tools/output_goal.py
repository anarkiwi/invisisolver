"""Recover a room goal from a supplied fragment of V3 output."""

from tools import model, room_closure, room_map, story_goal, symbolic, victory_slice


def room_event(index, ir, owner, tests):
    """Require one room owner and one consistent literal event binding."""
    rows = list(model.exits(index.fields, ir["grammar"]["directions"]))
    rooms = room_map.rooms_for(rows, index.fields)
    owners = {
        int(root.split(":")[1])
        for root in index.roots[owner]
        if root.startswith("property:")
    }
    events = [(values, include) for k, values, include in tests if k == "input:0"]
    bound = {values[0] for values, include in events if include and len(values) == 1}
    if len(owners) != 1 or not owners <= rooms or len(bound) != 1:
        return None
    event = bound.pop()
    if any((event in vs) != include for vs, include in events):
        return None
    return owners.pop(), event


def resolve(index, ir, goal):
    """Check whether the event suffices, or a final motion command is needed."""
    owner, pc = goal["routine"], goal["pc"]
    fn = index.functions[owner]
    tests = [
        victory_slice.predicate(fn, branch, truth)
        for branch, truth in fn["guards"][str(pc)]
    ]
    binding = room_event(index, ir, owner, tests)
    if not binding:
        return "unresolved room event"
    goal["room"], goal["event"] = binding
    goal["guards"] = [
        test for test in tests if test[0] in index.fields and test[0] not in index.roles
    ]
    compiler = symbolic.Compiler({"fields": index.fields, "functions": ir["functions"]})
    live = compiler.summary(owner, 0, pc).live
    valid = [*goal["guards"], ("input:0", [goal["event"]], True)]
    if room_closure.equivalent(compiler, live, valid):
        return "ready"
    if compiler.unsupported:
        return "unsupported handler"
    goal["commands"] = sorted(set(story_goal.directions(ir, index, goal)))
    return "ready" if goal["commands"] else "unresolved output guards"


def recover(args, index, marker, ir):
    """Resolve one marker, retaining diagnostics for unlifted or ambiguous sites."""
    goal = {"room": None, "guards": [], "commands": []}
    if not marker.strip():
        raise ValueError("empty output marker")
    matches = set(story_goal.decode(args.story, args.solver, index.functions, marker))
    if len(matches) != 1:
        return dict(goal, status="ambiguous output" if matches else "missing output")
    owner, pc = matches.pop()
    goal.update(routine=owner, pc=pc)
    if owner not in index.functions:
        return dict(goal, status="unlifted output", reason=ir["opaque"].get(str(owner)))
    if not any(
        e["op"] == "output" and e["pc"] == pc for e in index.functions[owner]["effects"]
    ):
        return dict(goal, status="not an output site")
    goal["status"] = resolve(index, ir, goal)
    return goal

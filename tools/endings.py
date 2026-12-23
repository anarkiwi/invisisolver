"""Hand-selected V3 goal slices for the single-player development fixtures."""

import networkx as nx
import z3

from tools.model import exits
from tools.symbolic import Compiler, ENTRY, word

ZORK = "37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79"
PLANET = "94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e"
PANEL = {
    ZORK: (44, "Inside the Barrow", "Your score is 350 (total of 350 points)"),
    PLANET: (
        52,
        "promotion to Lieutenant First Class",
        "Your score would be 80 (out of 80 points)",
    ),
}


def boundary(game, state):
    """Cut the demonstration at the score unlock or final lift entrance."""
    if game == ZORK:
        return state["global:107"] == 1
    return state["parent:52"] == 113 and all(
        state[f"global:{s}"] for s in (55, 59, 117)
    )


def reachable(compiler, root, site, args, values):
    """Require a feasible handler prefix under the selected prompt facts."""
    fn = compiler.functions[str(root)]
    result = compiler.summary(root, 0, site).bind(
        ENTRY, list(map(word, args)), fn["defaults"]
    )
    solver = z3.Solver()
    solver.add(
        result.live, *(compiler.memory.read(ENTRY, k) == v for k, v in values.items())
    )
    return solver.check() == z3.sat


def barrow(compiler, grammar, state):
    """Route through enabled exits and bind the ending's WALK direction."""
    directions = grammar["directions"]
    graph = nx.DiGraph()
    for row in exits(compiler.memory.fields, directions):
        if "to" in row and state.get(row.get("condition"), 1):
            graph.add_edge(row["object"], row["to"], cmd=row["directions"][0])
    route = nx.shortest_path(graph, state["parent:44"], 244)
    commands = [graph[a][b]["cmd"] for a, b in nx.utils.pairwise(route)]
    choices = [
        names[0]
        for code, names in directions.items()
        if reachable(
            compiler, 43064, 43093, [1], {"global:86": 140, "global:72": int(code)}
        )
    ]
    return commands + [min(choices, key=lambda c: (len(c), c))]


def lift_exit(compiler, state):
    """Bind the selector and the timer callback before evaluating the exit."""
    fn = compiler.functions["41402"]
    (call,) = [e for e in fn["effects"] if e["pc"] == 41412]
    _, callback, delay = [a["word"] for a in call["args"]]
    ticks = compiler.summary(52104, 0).memory
    step = z3.simplify(compiler.memory.read(ticks, "global:133")).as_long()
    fn["effects"] = [e for e in fn["effects"] if e["pc"] >= 41437]
    press = compiler.summary(41402, 0, 41440)
    arrival = compiler.summary(callback * 2, 0).bind(press.memory, [], [])
    end = compiler.summary(77566, 0).bind(arrival.memory, [], [])
    solver = z3.Solver()
    verb = compiler.memory.read(ENTRY, "global:123")
    solver.add(
        press.live,
        arrival.live,
        end.live,
        end.result == 190,
        compiler.memory.read(ENTRY, "global:174") == state["global:174"],
    )
    if solver.check() != z3.sat:
        raise ValueError("lift cannot reach the cryo anteroom")
    return solver.model().eval(verb).as_long(), (delay + step - 1) // step


def anteroom(compiler, grammar, state):
    """Check repairs at the success output and render the timed transition."""
    flags = {f"global:{k}": state[f"global:{k}"] for k in (55, 59, 117)}
    if not reachable(compiler, 77612, 78302, [6], flags):
        raise ValueError("unrepaired systems")
    action, waits = lift_exit(compiler, state)
    (push,) = [
        t["template"]
        for f in grammar["forms"]
        if f["action"] == action
        for t in f["templates"]
        if t["syntax"][1] == 0
    ]
    (direction,) = [
        r["directions"][0]
        for r in exits(compiler.memory.fields, grammar["directions"])
        if r.get("routine") == 77566 and r["object"] == state["parent:52"]
    ]
    return [push.replace("<direct>", "button")] + ["wait"] * waits + [direction]


def suffix(ir, fields, state):
    """Select the story-specific terminal subgraph."""
    compiler = Compiler({"fields": fields, "functions": ir["functions"]})
    solve = barrow if ir["story_sha256"] == ZORK else anteroom
    return solve(compiler, ir["grammar"], state)

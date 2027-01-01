"""Measure the shape of the solving problem for every pinned story.

Static measures come from the decoder and the p-code of dezorkify. Dynamic ones replay the winning
commands of a checked-in script and ask what else each of its prompts allows.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import tomllib

import dezorkify as dz
import numpy as np
from tqdm import tqdm

from tools.stories import pinned

SCRIPTS = Path("tests/scripts")
CATALOG = Path("tests/infocom.toml")
KEYS = {"enter": 13, "escape": 27, "delete": 8, "space": 32}
KEYS |= {name: 129 + n for n, name in enumerate(["up", "down", "left", "right"])}
KEYS |= {f"f{n}": 132 + n for n in range(1, 13)}
PIPELINE = "builtin.module(func.func(mem2reg),z-analyze{globals=true})"
FACT = re.compile(r"unit|#z\.numbers<([^>]*)>|#z\.range<(-?\d+) to (-?\d+) by \d+>")
ALIVE = (dz.Stop.LINE, dz.Stop.KEY)
NONSENSE = ["qzxv", "zzqx kjwq", "vqk xzj qqz"]


def story(name):
    """The path of a pinned story."""
    return Path("target/zork1.z3") if name == "zork1" else pinned(name)


def static(program):
    """The size of a story and of its code."""
    info, code = program.info(), program.disasm()
    ops = Counter(i["op"] for r in code["routines"] for i in r["code"])
    used = code["xrefs"]["globals"]
    return {
        "version": info["version"],
        "bytes": info["length"],
        "dynamic": info["map"]["static"],
        "objects": len(info["objects"]),
        "words": len(info["dictionary"]),
        "routines": len(code["routines"]),
        "instructions": sum(ops.values()),
        "computed_calls": len(code["unresolved"]),
        "random_sites": ops["random"],
        "read_sites": ops["sread"] + ops["aread"] + ops["read_char"],
        "globals_read": sum(bool(g["read"]) for g in used.values()),
        "globals_written": sum(bool(g["write"]) for g in used.values()),
    }


def kind(facts):
    """What the analysis knows of a global, from its fact at every block."""
    numbers = set()
    for fact in facts:
        found = FACT.fullmatch(fact)
        if fact == "unit":
            return "unknown"
        if found[2] is not None:
            return "range"
        numbers |= {int(n) for n in found[1].split(",")}
    if len(numbers) == 1:
        return "constant"
    return "flag" if numbers <= {0, 1} else "set"


def analyzed(facts):
    """Counts of the facts that the analysis adds to p-code."""
    blocks = re.findall(r"z\.globals = \[([^\]]*)\]", facts)
    columns = zip(*[[m.group(0) for m in FACT.finditer(block)] for block in blocks])
    targets = re.findall(r"z\.dispatch [^\[\n]*\[([^\]]*)\]", facts)
    return {
        "never": facts.count("z.never"),
        "dispatch_open": sum(not t.strip() for t in targets),
        "globals": dict(Counter(kind(set(column)) for column in columns)),
        "assumes": re.findall(r'"(\w+)"', facts[: facts.index("z.bytes")]),
    }


def pcode(path, tool, image):
    """Counts of the p-code of a story, and of its facts if an image has the analysis."""
    text = subprocess.run(
        [tool, "pcode", path], capture_output=True, text=True, check=True
    ).stdout
    ops = Counter(re.findall(r"\bz\.([a-z]+)\b(?! =)", text))
    row = {"functions": text.count("func.func"), "explicit": ops["explicit"]}
    row |= {name: ops[name] for name in ("dispatch", "random", "line", "key", "stop")}
    if not image:
        return row
    return row | analyzed(analysis(text, image))


def analysis(text, image):
    """P-code with its slots promoted and its facts, from the image that has the analysis."""
    run = ["docker", "run", "-i", "--rm", "--ulimit", "core=0", image]
    run += ["irbridge", "run", "--major", "22", "--plugin-env", "Z_PLUGIN", "--"]
    run += ["mlir-opt", f"--pass-pipeline={PIPELINE}"]
    done = subprocess.run(run, input=text, capture_output=True, text=True, check=True)
    return done.stdout


def traces(name, solver, seeds):
    """The winning rows of a script, one for each seed."""
    done = subprocess.run(
        [solver, story(name), "--play", SCRIPTS / f"{name}.rhai"]
        + [f"--seeds=1-{seeds}", "--trace"],
        capture_output=True,
        text=True,
        check=True,
    )
    return [json.loads(line) for line in done.stdout.splitlines()]


def advance(states, command, **options):
    """Give one input of a trace to every state."""
    if command == "<time>":
        return states.run(timeout=True, **options)
    if command.startswith("<") and command.endswith(">"):
        name = command[1:-1]
        return states.run(key=KEYS.get(name) or ord(name), **options)
    return states.run([command], **options)


def replay(program, commands, coverage):
    """The state at every prompt of a solution, the first one included."""
    states = program.start(seeds=[1]).states
    for command in commands:
        turn = advance(
            states[len(states) - 1 :], command, coverage=coverage, text=False
        )
        assert turn.stop[0] != dz.Stop.REFUSED, (command, turn.error(0))
        states = states + turn.states
    return states


def ending(turn):
    """What tells the end of a play from another one: where it stops, the score and the words."""
    score = turn.states.score()
    score = np.zeros(len(turn.states), int) if score is None else score
    texts = [re.sub(r"\d+", "#", text) for text in turn.texts()]
    return list(zip(turn.stop.tolist(), turn.pc.tolist(), score.tolist(), texts))


def tables(program):
    """Which bytes of dynamic memory are object entries, and which are globals."""
    info = program.info()
    old = info["version"] <= 3
    entries = info["map"]["objects"] + (62 if old else 126)
    objects = np.zeros(info["map"]["static"], bool)
    objects[entries : entries + len(info["objects"]) * (9 if old else 14)] = True
    globals_ = np.zeros_like(objects)
    globals_[info["map"]["globals"] : info["map"]["globals"] + 480] = True
    return objects, globals_ & ~objects


def mask(kept):
    """A mask that leaves out all but the kept bytes, and the random numbers."""
    edges = np.flatnonzero(np.diff(np.r_[False, ~kept, False]))
    return dz.Mask(edges.reshape(-1, 2).astype(np.uint32), random=True)


def keys(layout, here):
    """Two masks: all but the object entries, and all but them and the globals that count.

    Lines that mean nothing show the globals that every turn writes, which do not count.
    """
    objects, globals_ = layout
    written = np.zeros_like(objects)
    _, start, stop = here.run(NONSENSE, text=False).changes()
    for first, last in zip(start.tolist(), stop.tolist()):
        written[first:last] = True
    return mask(objects), mask(objects | globals_ & ~written)


def survivors(nexts, rest, won):
    """How many states end as the solution does by the rest of its commands."""
    for command in rest[:-1]:
        nexts = advance(nexts, command, text=False).states
    return sum(end == won for end in ending(advance(nexts, rest[-1])))


def probe(here, choices):
    """Type each line of the solution and each single word at one prompt."""
    lines, words, coverage, layout = choices
    masks = keys(layout, here)
    turns = here.run(lines, coverage=coverage, text=False)
    nexts = turns.states[np.flatnonzero(np.isin(turns.stop, ALIVE))]
    single = here.run(words, text=False).states
    return nexts, {
        "distinct": [len(nexts.unique(m)) for m in masks],
        "ended": int((turns.stop == dz.Stop.QUIT).sum()),
        "words_distinct": [len(single.unique(m)) for m in masks],
        "tried": len(nexts),
    }


def branching(states, commands, choices, samples):
    """What the prompts of a solution allow, with its own lines and with single words.

    A line of the solution is typed at a prompt before the rest of the solution goes on, and the
    play survives if it ends as the solution does.
    """
    won = ending(advance(states[len(states) - 2 : len(states) - 1], commands[-1]))[0]
    rows = []
    picks = np.unique(np.linspace(0, len(commands) - 1, samples).astype(int))
    for at in tqdm(picks.tolist(), desc="prompts", leave=False):
        here = states[at : at + 1]
        if here.stop()[0] == dz.Stop.LINE:
            nexts, row = probe(here, choices)
            survive = survivors(nexts, commands[at:], won)
            rows.append(row | {"turn": at, "survive": survive})
    return rows


def told(turns, lines):
    """What the trace of a winning play says of it."""
    commands = [t["command"] for t in turns if t["command"] is not None]
    return {
        "lines": len(lines),
        "words_used": len({w for c in lines for w in re.findall(r"[a-z0-9]+", c)}),
        "longest_line": max(len(c.split()) for c in lines),
        "keys": sum(c.startswith("<") and c != "<time>" for c in commands),
        "timeouts": commands.count("<time>"),
        "random_turns": sum(bool(t.get("random")) for t in turns),
        "rooms": len({t["room"] for t in turns if t.get("room")}),
        "tasks": len({t["task"] for t in turns if t.get("task")}),
        "globals_changed": len({g for t in turns for g in t.get("globals", {})}),
        "objects_moved": len({m[0] for t in turns for m in t.get("moved", [])}),
    }


def solution(program, rows, samples):
    """The shape of the winning play of a script."""
    first = rows[0]["turns"]
    commands = [t["command"] for t in first if t["command"] is not None]
    lines = sorted({c for c in commands if not c.startswith("<")})
    coverage = dz.Coverage()
    states = replay(program, commands, coverage)
    played = len(coverage)
    score = states.score()
    gains = [] if score is None else np.flatnonzero(np.diff(score) > 0)
    choices = (lines, sorted(set(program.dictionary)), coverage, tables(program))
    return told(first, lines) | {
        "turns": [len(r["turns"]) - 1 for r in rows],
        "score_gains": len(gains),
        "score_gap": int(np.diff(np.r_[0, gains, len(commands)]).max()),
        "final_score": None if score is None else int(score[-1]),
        "covered": played,
        "probes": branching(states, commands, choices, samples),
        "covered_with_probes": len(coverage),
    }


def explore(path, tool):
    """How many sides of branches random play takes, and how many need a change of memory."""
    done = subprocess.run(
        [tool, "explore", path, "--json"], capture_output=True, text=True, check=True
    )
    found = json.loads(done.stdout)
    led = sum(bool(s["way"]["changes"]) for s in found["sides"])
    return {
        "played": len(found["sides"]) - led,
        "changed": led,
        "left": len(found["left"]),
        "faults": len(found["faults"]),
    }


def measure(name, args):
    """Every measure of one story."""
    path = story(name)
    program = dz.Program.open(path)
    row = {"name": name, "sha256": program.sha256, "static": static(program)}
    row["pcode"] = pcode(path, args.dezorkify, args.image)
    row["explore"] = explore(path, args.dezorkify)
    if (SCRIPTS / f"{name}.rhai").exists():
        rows = traces(name, args.solver, args.seeds)
        row["solution"] = solution(program, rows, args.samples)
    return row


def table(head, rows):
    """A table of Markdown."""
    lines = [head, ["---"] + ["--:"] * (len(head) - 1)] + rows
    return "\n".join("| " + " | ".join(str(c) for c in line) + " |" for line in lines)


def code_row(row):
    """The size of a story, and what the analysis knows of its code."""
    size, code, tried = row["static"], row["pcode"], row["explore"]
    kinds = code.get("globals", {})
    return [row["name"], size["version"], size["bytes"] // 1024, size["objects"]] + [
        size["words"],
        size["routines"],
        size["instructions"],
        size["random_sites"],
        f"{code['dispatch'] - code.get('dispatch_open', 0)}/{code['dispatch']}",
        code.get("never", ""),
        "/".join(str(kinds.get(k, 0)) for k in ("constant", "flag", "set", "range")),
        f"{tried['played']}/{tried['changed']}/{tried['left']}",
    ]


def plan(name):
    """The tasks of a script, the constraints between them and the longest chain of those."""
    source = (SCRIPTS / f"{name}.rhai").read_text(encoding="utf-8")
    after = {
        task: re.findall(r'"([^"]*)"', needs)
        for task, needs in re.findall(r'^task\("([^"]*)", \[([^\]]*)\]', source, re.M)
    }
    after = {task: [n for n in needs if n in after] for task, needs in after.items()}
    depth = {}
    for task in after:
        stack = [task]
        while stack:
            waits = [n for n in after[stack[-1]] if n not in depth]
            if waits:
                stack += waits
            else:
                last = stack.pop()
                depth[last] = 1 + max((depth[n] for n in after[last]), default=0)
    chain = max(depth.values(), default=0)
    return f"{len(after)}/{sum(map(len, after.values()))}/{chain}"


def play_row(row):
    """The winning play of a story."""
    size, play = row["static"], row["solution"]
    return [
        row["name"],
        f"{min(play['turns'])}-{max(play['turns'])}",
        play["lines"],
    ] + [
        f"{play['words_used']}/{size['words']}",
        play["longest_line"],
        play["keys"] + play["timeouts"],
        f"{100 * play['random_turns'] // max(play['turns'][0], 1)}%",
        play["rooms"],
        plan(row["name"]),
        play["globals_changed"],
        play["objects_moved"],
        play["score_gains"] or "",
        play["score_gap"],
        f"{100 * play['covered'] // size['instructions']}%",
    ]


def choice_row(row):
    """What the prompts of the winning play allow."""
    play = row["solution"]
    probes = play["probes"]

    def middle(name, key):
        return int(np.median([p[name][key] for p in probes]))

    world = np.array([p["distinct"][0] for p in probes], float)
    tried = sum(p["tried"] for p in probes)
    return [
        row["name"],
        play["lines"],
        middle("distinct", 0),
        middle("distinct", 1),
    ] + [
        middle("words_distinct", 0),
        middle("words_distinct", 1),
        max(p["ended"] for p in probes),
        f"{100 * sum(p['survive'] for p in probes) // tried}%",
        round(float(np.log10(world).mean() * play["turns"][0])),
    ]


def report(output):
    """The tables of the measures in a directory."""
    rows = [
        json.loads(p.read_text(encoding="utf-8")) for p in sorted(output.glob("*.json"))
    ]
    played = [row for row in rows if "solution" in row]
    code = "Story Version KiB Objects Words Routines Instructions Random Dispatch Never"
    play = "Story Turns Lines Words Longest Keys Random Rooms Tasks Globals Objects Gains Gap"
    choice = "Story Lines Objects All Objects All Ended Survive Digits"
    return "\n\n".join(
        [
            table(code.split() + ["Globals", "Sides"], [code_row(r) for r in rows]),
            table(play.split() + ["Covered"], [play_row(r) for r in played]),
            table(choice.split(), [choice_row(r) for r in played]),
        ]
    )


def each(parser, measured, reported, more=()):
    """Measure the named stories, or the catalog and more, into one file each, or report."""
    parser.add_argument("output", type=Path)
    parser.add_argument("names", nargs="*")
    parser.add_argument("--report", action="store_true", help="print the tables")
    args = parser.parse_args()
    if args.report:
        print(reported(args.output))
        return
    names = args.names or sorted(
        [*tomllib.loads(CATALOG.read_text(encoding="utf-8"))["fixtures"], *more]
    )
    args.output.mkdir(parents=True, exist_ok=True)
    for name in tqdm(names, desc="stories"):
        target = args.output / f"{name}.json"
        if not target.exists():
            target.write_text(json.dumps(measured(name, args), indent=1))


def main():
    """Measure the named stories, or all of the catalog, into one file each."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--solver", default="target/release/invisisolver")
    parser.add_argument("--dezorkify", default="dezorkify")
    parser.add_argument(
        "--image", help="Dezorkify image with irbridge, LLVM 22 and Z_PLUGIN"
    )
    parser.add_argument("--seeds", type=int, default=5)
    parser.add_argument("--samples", type=int, default=24)
    each(parser, measure, report)


if __name__ == "__main__":
    main()

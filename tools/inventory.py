"""Run isolated, bounded searches on the pinned Infocom catalog."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

from fixturecache import Cache, Manifest, MissingFixture
from tqdm import tqdm

COMMANDS = "n s e w ne nw se sw u d in out look inventory wait yes no".split() + [
    "open door",
    "take all",
    "drop all",
    "light lamp",
    "read letter",
    "enter",
    "exit",
    "stand",
    "turn on light",
    "port",
    "starboard",
    "fore",
    "aft",
]
OPTIONS = ["256", "1", "--frotz", "--states=50000"]
PREFIXES = {"seastalker": ["Alex", "Smith", "yes"], "sampler": ["look", "z"]}
WIDTHS = ("--iw1", "--iw2")
THREADS = 2
TIMEOUT = 180


def attempt(command, log):
    """Count completed batches even when a story fails partway through."""
    with log.open("wb") as output:
        try:
            result = subprocess.run(
                command,
                env=dict(os.environ, RAYON_NUM_THREADS=str(THREADS)),
                stdout=output,
                stderr=subprocess.STDOUT,
                check=False,
                timeout=TIMEOUT,
            )
        except subprocess.TimeoutExpired:
            code = None
        else:
            code = result.returncode
    text = log.read_text(encoding="utf-8", errors="replace")
    batches = re.findall(
        r"^depth=(\d+)/\d+ frontier=\d+/\d+ states=(\d+) total=(\d+)", text, re.M
    )
    depth, states, executed = map(int, batches[-1] if batches else (0, 0, 0))
    if code is None:
        stop = "timeout"
    elif code == 0 and re.search("^goal reached:", text, re.M):
        stop = "hit"
    elif code and "panicked at" in text:
        stop = "panic"
    else:
        errors = re.findall("^Error: (.+)", text, re.M)
        stop = errors[-1] if errors else f"exit {code}"
    return {
        "stop": stop,
        "depth": depth,
        "states_before_batch": states,
        "executed": executed,
    }


def search(solver, story, name, goal, directory):
    """Keep the generator failure alongside any literal-command fallback."""
    version = story.read_bytes()[0]
    base = [solver, story, goal or "@ffffffff", *OPTIONS]
    if name in PREFIXES:
        prefix = directory / f"{name}.txt"
        prefix.write_text("\n".join(PREFIXES[name]), encoding="ascii")
        base.append(f"--from={prefix}")
    generator = "--actors" if name == "suspended" else "--explore"
    runs = {}
    for width in WIDTHS:
        label = width[2:]
        generated = attempt(
            [*base, width, generator, *COMMANDS], directory / f"{name}-{label}.log"
        )
        runs[label] = generated
        if version != 3 or generated["stop"] == "hit":
            break
        if not generated["executed"]:
            fallback = attempt(
                [*base, width, *COMMANDS], directory / f"{name}-{label}-literal.log"
            )
            runs[f"{label}-literal"] = fallback
            if fallback["stop"] == "hit":
                break
    return {"version": version, "generator": generator, "goal": goal, "attempts": runs}


def inventory(solver, directory, manifest, goals):
    """Freeze the inputs and keep partial reports if a later story fails."""
    cache = Cache()
    directory.mkdir(mode=0o700, parents=True)
    plan = {
        "solver": hashlib.sha256(solver.read_bytes()).hexdigest(),
        "stories": {name: entry.sha256 for name, entry in manifest.items()},
        "goals": goals,
        "options": OPTIONS,
        "commands": COMMANDS,
        "threads": THREADS,
        "widths": WIDTHS,
        "timeout": TIMEOUT,
        "prefixes": PREFIXES,
    }
    (directory / "plan.json").write_text(json.dumps(plan, indent=2), encoding="utf-8")
    cache.prime_sources(manifest)
    with (directory / "results.jsonl").open("x", encoding="utf-8") as results:
        for name, entry in tqdm(manifest.items(), unit="story"):
            try:
                story = cache.resolve(entry)
            except MissingFixture:
                row = {"missing": True}
            else:
                row = search(solver, story, name, goals.get(name), directory)
            print(json.dumps({"name": name, **row}), file=results, flush=True)


def main():
    """Collect a private inventory in a new directory."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument(
        "--panel",
        choices=("development", "transfer", "reserve"),
        help="run only the selected catalog representatives (default: full catalog)",
    )
    args = parser.parse_args()
    manifest = Manifest.load("tests/infocom.toml")
    goals = json.loads(Path("tests/infocom.json").read_bytes())
    if args.panel:
        panels = json.loads(Path("tests/infocom.panels.json").read_bytes())
        names = panels[args.panel]
        manifest = {name: manifest[name] for name in names}
        goals = {name: goals[name] for name in names}
    inventory(
        args.solver,
        args.output,
        manifest,
        goals,
    )


if __name__ == "__main__":
    main()

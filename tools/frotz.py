"""Replay inputs in the solver's interpreter and in dfrotz, and compare what the story prints.

Inputs use dfrotz syntax: one line for each prompt, one key for a key prompt, \\1 to \\0 for F1 to
F10, \\^ \\. \\< \\> for the cursor keys and \\t to let a timer run out. The comparison covers
the transcript, which the inputs have to turn on. --screen DFROTZ adds the lower window before that
and the upper window, from a build that shows text in every style.
"""

import argparse
from itertools import takewhile
import json
from pathlib import Path
import subprocess
import tempfile

from tqdm import tqdm

DFROTZ = "/usr/games/dfrotz"
SOLVER = Path("target/release/invisisolver")
PROMPTS = ("ReadLine", "ReadChar")
FILES = ("Save", "Restore")


def replay(story, inputs, seed):
    """Play the inputs in the solver's interpreter and return what it shows at every stop."""
    run = subprocess.run(
        [SOLVER, story, "--replay", inputs, str(seed)],
        capture_output=True,
        text=True,
        check=False,
    )
    if run.returncode:
        raise ValueError(run.stderr)
    return [json.loads(line) for line in run.stdout.splitlines()]


def keyboard(stops, inputs, version):
    """Show the whole screen before each input and name the files that dfrotz asks for.

    No file can be saved or restored.
    """
    lines = iter(inputs)
    opened = before = False
    for stop in stops:
        if stop["recording"] and not before and (version >= 5 or not opened):
            opened = True
            yield "transcript"
        before = stop["recording"]
        if stop["stop"] in FILES:
            yield "/nonexistent/file"
        elif stop["stop"] in PROMPTS:
            line = next(lines, None)
            if line is None:
                return
            yield from ("\\s", line)


def dfrotz(program, story, keys, seed):
    """Return the screens and the transcript of dfrotz."""
    with tempfile.TemporaryDirectory() as folder:
        run = subprocess.run(
            [program, "-q", "-m", "-p", "-Z0", "-S0", "-w80", "-h24"]
            + ["-r", "sf0.001", "-s", str(seed), Path(story).resolve()],
            input="".join(f"{key}\n" for key in keys),
            capture_output=True,
            text=True,
            check=True,
            cwd=folder,
        )
        transcript = Path(folder, "transcript")
        return run.stdout, transcript.read_text("utf-8") if transcript.exists() else ""


def squeeze(text):
    """Remove white space, which depends on where lines wrap."""
    return "".join(text.split())


def differences(stops, inputs, output, compare_screen):
    """Describe where dfrotz shows something else."""
    screens, transcript = map(squeeze, output)
    lines = iter(inputs)
    early, late, rows = [], "", []
    for stop in stops:
        rows += stop["upper"].splitlines()
        late += stop["transcript"]
        if not late:
            early += stop["text"].splitlines()
        if stop["stop"] in PROMPTS:
            line = next(lines, "")
            if stop["recording"] and stop["stop"] == "ReadLine" and not stop["cursor"]:
                late += line.partition("\\")[0]
    late = squeeze(late)
    if late != transcript:
        same = takewhile(lambda pair: pair[0] == pair[1], zip(late, transcript))
        at = len(list(same))
        yield f"transcript: {late[at:at + 80]!r} instead of {transcript[at:at + 80]!r}"
    if compare_screen:
        at = 0
        for line in map(squeeze, early):
            found = screens.find(line, at)
            if found < 0:
                yield f"screen: {line!r} instead of {screens[at:at + 80]!r}"
            at = max(at, found)
        yield from (f"upper window: {r!r}" for r in rows if squeeze(r) not in screens)


def compare(story, inputs, seed, screen=None):
    """Return the differences between the interpreters."""
    lines = Path(inputs).read_text("utf-8").splitlines()
    stops = replay(story, inputs, seed)
    keys = list(keyboard(stops, lines, Path(story).read_bytes()[0]))
    output = dfrotz(screen or DFROTZ, story, keys, seed)
    return list(dict.fromkeys(differences(stops, lines, output, screen)))


def main():
    """Compare one story on several seeds."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("--seeds", type=int, default=1, help="compare seeds 1 to N")
    parser.add_argument("--screen", type=Path, metavar="DFROTZ")
    args = parser.parse_args()
    failed = False
    for seed in tqdm(range(1, args.seeds + 1), unit="seed"):
        for difference in compare(
            args.story, args.inputs, seed, args.screen and args.screen.resolve()
        ):
            failed = True
            print(f"seed {seed}: {difference}")
    raise SystemExit(failed)


if __name__ == "__main__":
    main()

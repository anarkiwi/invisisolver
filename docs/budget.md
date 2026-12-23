# Five-minute search from boot

This development experiment compares VM exploration with and without a backward pass. Both arms receive a release binary, seed 1, a terminal instruction and a small joint goal from the [finite domain queries](finite.md). The terminal instruction and goal fields are supplied evaluation inputs. Search has no walkthrough, source, repair operators, checkpoints or winning replay.

## Reproduce

Prepare the [study environment](stoneburner.md) and release solver. Run the three compilation commands in [finite domains](finite.md) to produce `target/finite-GAME.json`. The exporter ignores the abstract witness. Only the scoring command requires [paired replay reports](fidelity.md), [hand operators](ir-panel.md) and dfrotz. Keep the whole study private.

```sh
set -e
umask 077
out=target/deadline
mkdir -p "$out"
cp target/release/invisisolver "$out/solver"
for game in planetfall zork1 suspended; do
    python -m tools.budget_input "target/$game.z3" "target/finite-$game.json" \
        --solver "$out/solver" >"$out/$game.json"
done
python -m tools.budget_run "$out/panel" "$out" --solver "$out/solver" --seconds 300
python -m tools.budget_score "$out/panel" --solver "$out/solver" >"$out/summary.json"
jq '.arms,.forward,.bidirectional' "$out/summary.json"
```

The runner hashes the compiled inputs, including command order, stories, executable and driver. It launches six concurrent single-worker searches. Each has its own elapsed-time limit. Resume the same run with identical arguments to fill missing reports. Use a fresh directory after an input change. The native interface also runs one case independently.

```sh
target/deadline/solver target/planetfall.z3 --budget-search \
    target/deadline/planetfall.json bidirectional 300 1
```

The timer starts before model loading and boot. No further VM probe starts after the deadline. An in-flight probe can finish. Input extraction, final replay and scoring are separate. Host load can change the number of probes completed. A run can stop early on a terminal hit or empty queue.

## Search semantics

* Ground directions and handler parameters from the story grammar, including numeric inputs and addressed actors. Keep one spelling per selected form and noun. Add waits, directions, zero-argument actions and common unary verbs. A binary template requires both nouns to have positive constraints. Scope uses the actor, room and nearby or unparented objects. The resulting command set can miss legal actions.
* Start both arms at the first VM prompt. Order command bindings by satisfied guards, producer layer and frozen index. The forward control has no producer layers. A probe restores the source prompt, executes one command and retains its concrete successor. The model predicts sparse writes for comparison. A failed prediction never replaces VM state.
* Deduplicate on the object directory, room, truth values of static guards and goal tests, plus the bytes of arithmetic targets. Store the concrete prompt until expansion and retain parent links for reconstruction. The projection can merge prompts with different clocks, parser state or random streams.
* The backward arm indexes producers by written field. Regress the joint goal through simultaneous assignments, offset comparisons and modular translations. Preserve unsatisfied sibling goals and reject incompatible literal overwrites. Each producer contributes at most one predecessor conjunction, at its first compatible layer. This bounds cycles but loses alternatives. Unresolved guards, unsupported call effects and ignored command constraints make these predecessor sets approximate.
* Prioritize more satisfied goal tests, then more fully matched backward conjunctions and more distinct backward tests. Both arms break ties with object and room novelty, shorter depth and insertion order. A join is a guidance signal. Only VM execution can demonstrate a suffix.
* On a miss, return the best retained prompt by goal and backward rank, then number of objects with changed parent or attribute bytes, then earliest discovery. Replay the selected trace in a fresh seeded VM and require the same final prompt or terminal hit. A PC hit alone does not establish a win. The scorer requires the independent dfrotz ending and score or rank markers.

## Evidence

`probes` counts attempted commands, `expanded` counts source prompts started, `retained` includes boot, and `depth` is the deepest retained or terminal path. Peak memory is Linux process high-water RSS in KiB. The native `predicted` and `matched` count applicable rule instances and instances whose complete predicted writes agree on newly retained successors. Extra VM effects are allowed.

The [Stoneburner](stoneburner.md) ledger pairs by story. It protects wins and, for joint wins, length and probes. Progress measures are diagnostic. Only the selected trace is scored. Offline replay compares complete nonempty parent and attribute changes, including old values. A longest common subsequence gives `matched`. Consecutive matches in both event sequences form an island. `longest` is the longest common contiguous run. `prefix` is the length of the demonstrated event prefix observed in order with gaps allowed. `deepest` is the last demonstration turn in the selected alignment. A late isolated match does not imply the intervening puzzles were solved. Location coverage counts distinct required actor and room pairs actually visited.

## Check vocabulary after search

Compare grammar bindings before applying dynamic scope. This counts a demonstrated turn if any generated spelling shares its actor, routine, object arguments and direction. Unparsed turns, including some numeric commands, are outside this diagnostic. A shared binding can still fail in the VM. The columns give matching turns, parsable turns, all turns and the first five missing turn indices.

```sh
python - <<'PY'
from pathlib import Path
import json
import subprocess
from tools import bindings, invert
from tqdm import tqdm
for game in ("planetfall", "zork1", "suspended"):
    root = Path("target/deadline")
    story = Path("target", game + ".z3")
    ir = json.loads(subprocess.check_output([root / "solver", story, "--ir", "--handlers"], stderr=subprocess.PIPE))
    index = bindings.compile_index(story, ir)
    commands = json.loads((root / (game + ".json")).read_bytes())["commands"]
    def keys(text):
        return {(p["actor"], *invert.signature(p)) for p in bindings.parse(index, text)}
    vocab = {k for row in commands for k in keys(row["text"])}
    rows = json.loads(Path(f"target/fidelity-{game}.json").read_bytes())["seeds"]["1"]["turns"]
    covered, missing = [], []
    for i, row in enumerate(tqdm(rows, desc=game), 1):
        options = keys(row["main"]["command"])
        if options:
            (covered if vocab & options else missing).append(i)
    print(game, len(covered), len(covered) + len(missing), len(rows), missing[:5])
PY
```

## Development results

Seed 1, 300 seconds per arm and story, concurrent runs. The reference for the protected literal suites was `29bbf6e`. Both suites tied with protected work. The timed executable digest starts with `0caf4ebf`. The final build uses Rust's array slice iterator for the same nine-byte object comparison. Both builds passed the literal comparisons. The incumbent policy is unchanged.

| Story | Arm | Probes | Expanded prompts | Retained prompts | Depth | Peak MiB | Trace length | Trace locations |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Planetfall | Forward | 3,741,064 | 12,478 | 44,313 | 8 | 576 | 6 | 1/65 |
| Planetfall | Bidirectional | 3,714,040 | 12,389 | 43,883 | 8 | 570 | 6 | 1/65 |
| Zork I | Forward | 2,651,168 | 15,886 | 44,389 | 25 | 445 | 8 | 5/83 |
| Zork I | Bidirectional | 2,657,672 | 15,927 | 44,491 | 25 | 446 | 8 | 5/83 |
| Suspended | Forward | 2,100,328 | 10,543 | 130,637 | 18 | 1,486 | 14 | 6/25 |
| Suspended | Bidirectional | 2,066,405 | 9,905 | 129,211 | 18 | 1,475 | 17 | 6/25 |

Neither arm hit a terminal PC or satisfied any supplied goal fact. The backward pass generated 52 predecessor conjunctions for Planetfall, 3 for Zork I and 32 for Suspended. No newly retained prompt satisfied a complete predecessor. The selected traces matched zero complete demonstrated object-change events, even where individual object changes overlapped. These are trace measurements. They cannot rule out progress elsewhere in the frontier. Stoneburner returned `retain` without gains or losses.

The static vocabulary check found a shared binding on 271 of 312 parsable Planetfall turns, 323 of 383 in Zork I and 18 of 52 in Suspended. The respective model sizes were 2,093, 1,689 and 5,274 command bindings. Missing bindings make exhaustive coverage of these demonstrations unlikely even before checking dynamic scope.

### Planetfall clock diagnostic

See [equality saturation and VM time](saturation.md) for the follow-up experiment with inferred timer rows and the full command set.

Of 3,714,040 bidirectional probes, 3,670,158 returned to an existing projected state. To isolate the effect of projection, restrict the forward arm to waiting and query the opening hatch. This diagnostic uses knowledge of the opening sequence and is excluded from the ledger.

```sh
out=target/deadline
jq '.commands |= map(select(.text=="wait")) | .goal={"attribute:182:11":1}' \
    "$out/planetfall.json" >"$out/only-wait.json"
jq '.rules += [{"guards":[],"effects":{},"deltas":{"global:2":40}}]' \
    "$out/only-wait.json" >"$out/only-clock.json"
for model in only-wait only-clock; do
    "$out/solver" target/planetfall.z3 --budget-search "$out/$model.json" forward 1 1
done
```

The extra rule has no command binding. In forward mode its only effect is to retain the two clock bytes in the key. The VM computes all updates. The original projection merges the second wait with the first and exhausts the queue after two probes. The clock projection retains 13 prompts and reaches the hatch. A direct VM replay shows the hatch opens on wait eight and `in` enters the pod on turn nine. With both commands available, the original projection exhausts four states without entering the pod. The clock projection enters it. This establishes a concrete state-merging failure. It does not establish that retaining every clock tick will scale to the full search.

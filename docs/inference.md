# Walkthrough probes and transition inference

## Walkthrough oracle

Run from the repository root after the [build and fixture steps](../README.md). The reproduction scripts also need Bash, Perl, jq and /usr/games/dfrotz 2.54.

```sh
RAYON_NUM_THREADS=4 tests/walkthroughs.sh
target/release/invisisolver target/zork3.z3 --oracle 'you exit the puzzle' target/oracle/puzzle 1 >target/probes.json
jq '.steps[65:67]' target/probes.json
```

Supply one command per nonempty line. The baseline must first hit the specified goal on the last command. Use a distinctive text fragment, room, instruction address or containment goal. Replay uses dfrotz-compatible seeded random draws.

Each row describes the prompt **before** the numbered command, starting at 1. The VM forks that prompt and independently tries deletion, substitution with `wait`, and swapping with the next distinct adjacent input. Each trial runs the unchanged remainder until the goal, termination or exhaustion. Null swaps mean identical adjacent inputs or end of script. A successful swap preserves reachability under this suffix. Intermediate states can differ. Multiple successful deletions may conflict.

The initial partition uses the status room and all nine-byte object records, excluding property data. For each class, run every remaining command sequence starting within the class from each of its prompts. The list of successful starting indices is the response signature. A difference proves the two prompts cannot safely be merged for that goal. Identical answers leave other suffixes untested. The refined count retains the initial partition and splits it by signature. It measures neither the total reachable graph nor its minimal size. For n prompts the worst case costs O(n³) VM turns and O(n²) output. Rayon distributes prompt rows.

## Published routes

The script fetches checksum-pinned [IF Archive solutions](https://www.ifarchive.org/indexes/if-archive/infocom/hints/solutions/) into ignored storage. Results below use seed 1. Swaps exclude pairs of identical commands.

| Goal | Inputs | Initial classes | Refined | Single deletions preserving goal | Successful swaps |
|---|---:|---:|---:|---:|---:|
| [Zork I](https://www.ifarchive.org/if-archive/infocom/hints/solutions/zorkI.step1) painting deposited | 21 | 21 | 21 | 3 | 6/19 |
| [Zork II](https://www.ifarchive.org/if-archive/infocom/hints/solutions/zorkII.step1) Riddle Room | 20 | 20 | 20 | 2 | 6/16 |
| [Zork III](https://www.ifarchive.org/if-archive/infocom/hints/solutions/zorkIII.step) ladder exit | 126 | 15 | 118 | 48 | 8/54 |
| [Planetfall](https://www.ifarchive.org/if-archive/infocom/hints/solutions/planetfall.step1) Courtyard | 31 | 12 | 29 | 14 | 4/7 |
| [Suspended](https://www.ifarchive.org/if-archive/infocom/hints/solutions/suspended.txt) victory | 71 | 69 | 70 | 15 | 32/70 |

- Zork I uses the opening segment. Every prompt already differs in the initial projection, so this trace provides no collision test.
- Zork II adds the guide's suggested southeast attempt. Under seeds 1, 2 and 3 the same commands lead to Riddle Room, Cobwebby Corridor and Topiary respectively. Plan for the observed destination.
- Zork III joins the repository's access prefix to the published Royal Puzzle sequence. Prompts 66 through 126 share one initial class and produce 61 signatures. A solver needs hidden state such as wall positions, location and previous input for AGAIN. This experiment does not isolate the contribution of each.
- Planetfall expands the initial delay into eight waits. Removing any one of those breaks the route. Each of the thirteen later pod waits can individually be removed. Clock sensitivity changes by phase.
- Suspended inserts two inspections and a location check before the final cable replacement. The script reads the transmitted code in dfrotz and converts each three-letter half into a circle order. Seeds 1 through 3 all win. The fixed replay still succeeds if command 56 is deleted because it already contains the answer. A policy starting without that information must account for the observation. The oracle does not require a particular casualty count.

## Inference from compiled stories

```sh
target/release/invisisolver --adventures target/native 0 32 --zil
target/release/invisisolver target/native/0/property.z3 --infer 'You have won' >target/model.json
tests/inference.sh target/native target/native
```

The first argument to the test script holds numbered story directories and the second holds corresponding reference directories. They may be physically separated. The solver receives only the binary and the ending substring. The script checks reference data after all predictions and independent dfrotz replays.

The extractor identifies the player from startup placement, reads direction properties and grammar hints, locates a unique packed routine property, and follows control-flow guards on literal writes and the ending. It models standard open, pickup, implicit pickup and placement operations. A queued callback clearing a flag provides the timer duration. A slot can bind to a global, parent, attribute or scalar property. Output keeps these physical bindings separate from the normalized rules.

Rules require every guard pair to match. A positive timer ticks down before the assignments. Breadth-first search minimizes commands within this model up to one million retained states. Replay checks the projection at each prompt and forks all other enabled rules for one step. Terminal victory is checked by output.

Across seeds 0–31, all three storage layouts per seed produced identical normalized models and plans. All 96 plans won in dfrotz, matched the reference witness lengths and timer windows, and passed 9,855 alternative transition checks in the instrumented VM. The corpus was used for development. The comparisons cover these observables and do not establish equality with every reference transition.

This extractor targets the [generated ZILF family](zil.md). It assumes adjacent parser globals, standard English verbs, simple object placement, literal effects grouped by action and one active countdown. Unsupported branches can be missed. Disabled actions and deeper alternatives remain unchecked. The five commercial games above use the separate walkthrough probe.

# Walkthrough probes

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

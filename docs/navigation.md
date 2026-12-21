# Reconstructing Suspended travel

Run from the project root after the [fixture setup](refinement.md).

```sh
cargo build --release --locked
RAYON_NUM_THREADS=2 tests/navigation.sh
cd target/oracle
jq '.slots[] | select(.support != [])' nav1.json
jq -r '.compact[]' nav1.json | /usr/games/dfrotz -m -p -s 1 ../suspended.z3
```

Use `invisisolver STORY --navigate GOAL COMMAND_FILE [SEED]` for another winning Suspended trace. Each input occupies one line. Use a fixed seed and a goal first achieved on the final non-navigation input.

## What the solver keeps

The oracle records prompt snapshots, the addressed robot and the input slot for each English `go` instruction. Unqualified orders inherit the last explicit addressee. Vehicle operations, dragging, and all other commands remain in place. The solver removes every travel order before generating replacements. It retains the actor's observed position at the end of each uninterrupted run of parent changes and the prompt when it was observed. It also checks the next stationary prompt if observed. A partial journey at the end of the trace only supplies a waypoint.

The route generator uses the story's room labels, object synonyms and exit properties. It tests directed moves and named destinations with Suspended's own autopilot. A stationary actor also permits a wait candidate. Working backwards means the intervening commands for a journey are available even when another robot sets off during the trip. Each group of candidates runs in parallel from the original prompt. The solver then searches their combinations from the initial prompt, restoring VM snapshots when an arrival constraint or the goal fails. Local filtering uses one provisional suffix and may miss solutions requiring other combinations.

## Reading the report

- `commands` is the reconstructed plan. Candidate order favors preserving the next prompt's seeded random stream. The search increases the number of slots allowed to deviate from the first choice, so a single early mismatch can be repaired without exhausting all later combinations. `rejected` counts failed branches including repeated prefixes.
- `slots` lists one-based turn numbers, robot names, candidate orders and replacements. `path` and `replay_path` are sequences of parent IDs. Pair successive IDs to recover the observed directed edges. Look up labels in `rooms`. Distinct rooms can have the same label. `hold` records whether a stationary prompt followed the trip.
- `support` lists intervening turns retained by a greedy experiment. From the reconstructed starting prompt, try replacing all intervening inputs with waits. If the robot misses the waypoint, restore the sequence and test each substitution in order, keeping successful substitutions. A retained input may affect timing, parser state or RNG. This test alone cannot identify a physical barrier.
- `compact` gives a second winning plan. `retained` maps it to one-based original turns. Repeatedly try deletion and then substitution with a wait, keeping each change only when the remaining suffix still reaches the goal. Stop when neither single edit works anywhere. This is local minimality for that goal and order. Compression releases the original waypoint constraints.

The procedure depends on Suspended's V3 robot layout and grammar. It neither learns a standalone map for unseen destinations nor resolves newly randomized reset codes. A different seed requires a valid solution for that seed.

## Release 8 results

The script renders `target/oracle/navigation1.html` and the corresponding reports for seeds 2 and 3. The three runs gave the same counts. The 23 reconstructed orders reproduced 139 parent changes across 48 location IDs and 74 distinct directed edges. Each replay followed the original intermediate paths. Different command strings alone do not demonstrate different physical paths.

| Objective | Inputs | Travel orders | Waits | Other inputs | Rank |
|---|---:|---:|---:|---:|---:|
| Reconstructed | 71 | 23 | 0 | 48 | 1 |
| Completion | 55 | 16 | 5 | 34 | 7 |
| Rank one | 57 | 17 | 5 | 35 | 1 |

The compact plans differ at three original turns. The rank-one plan sends Poet to Weather Control at turn 1, turns the dial at turn 10 instead of waiting, and retains a wait at turn 18. Both plans use the known codes for their seed. The remaining other inputs can include transportation, observations and timing effects. Their count is an upper bound on the number of non-travel inputs needed for these objectives.

Poet's leg at turn 41 reaches Primary Channel with the intervening orders replaced by waits except for turn 42, when Sensa puts the ramp at the dropoff. Removing that support causes the robot to miss the waypoint. In a separate seed 2 replay, changing Iris's turn 12 named destination to a westward step reached the same room but changed the later reset code. Both cases require testing the schedule as a whole.

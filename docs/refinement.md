# Learning state keys from successful walkthroughs

The [walkthrough oracle](inference.md) tests whether two prompts in the same room with identical object records can be distinguished by any of the supplied continuations. Refinement turns observed disagreements into memory offsets for subsequent search. It requires Z3 on PATH.

```sh
./prepare.sh
tests/fixtures.sh
cargo build --locked --release
RAYON_NUM_THREADS=2 tests/refinement.sh
```

The script uses the [walkthrough fixtures and dependencies](inference.md#walkthrough-oracle), compares each learned key to ordinary world pruning, and replays both computed routes in dfrotz. To run the two phases separately after fetching the fixtures, use the following commands.

```sh
solver=target/release/invisisolver
"$solver" target/zork3.z3 --refine=look 'you exit the puzzle' target/oracle/puzzle >target/report.json
jq '{story, refinement: (.refinement | {rooms, unresolved})}' target/report.json >target/key.json
"$solver" target/zork3.z3 'room=Side Room' 11 1 --world=target/key.json --frotz \
  --from=tests/royal.txt n ne e se s sw w nw 'push east wall' 'push south wall' \
  'push west wall' 'push north wall' 'get book' 'put book in slot'
```

## Training and validation

1. Group prompts by the status room and the V3 object records. For each prompt record which suffixes starting in its group still reach the walkthrough goal.
2. Fork each original prompt with `wait` and `inventory`. Add prompts that stay in the same group and differ from the original snapshots. Test them against the same suffixes. Different time costs and parser history can separate variables correlated on the original path.
3. For each conflicting pair choose a suffix with different outcomes. Trace its successful run, retaining dynamic memory bytes read before their first write across all turns. Cache the trace by starting prompt and suffix.
4. Form one constraint for each disagreement. At least one selected offset must differ between the snapshots and occur among the retained reads. Prefer bytes stable within equal response signatures in this group whenever available. Report pairs with no candidate separately.
5. Within each room, iteratively add disjoint violated constraints and solve for a minimum number of bytes using Z3. Ties favor lower addresses. Stop when all explainable training pairs are separated. The minimum applies to the filtered constraints. It need not identify the causal variables uniquely.
6. With the keys fixed, fork the original prompts with the probe action. Only predict when the full room, object records and selected bytes match training examples with a unanimous signature. Replay each predicted suffix to count false positives and false negatives. Unmatched and terminal forks contribute no predictions. The probe uses the same story, seed and suffix bank. This evaluates new command insertions, not transfer to arbitrary adventures.

Search loads only the story identity, unresolved count and per-room offsets. It checks the story release, serial and checksum, and rejects unresolved training pairs. Rooms without learned offsets use ordinary world pruning. This is a heuristic. Unsampled actions, RNG state, execution frames and hidden data can still invalidate merges. Use exact search if completeness is required within a bounded vocabulary and depth.

## Counterexamples

The first probe result is retained in `refinement.holdout`. Each entry of `counterexamples` gives the one-based insertion point, one-based suffix start and predicted outcome. A wrong prediction adds that fork and its entire observed row to training. The solver refits the keys and repeats until it sees no further wrong predictions. Each iteration must add a previously unseen prompt or stop. If memory reads cannot separate two prompts, the conflicting pair is reported as unresolved. `refinement.rechecks` records each subsequent evaluation on the same probe. These results include training data. Check matched counts because a more selective key may abstain. The exported room offsets and evidence describe the final fit.

## Experimental results

Seed 1, pinned V3 fixtures, [walkthrough segments](inference.md#published-routes). Each prediction tests a complete remaining command sequence. These tests share prompts and continuations and are correlated. The `look` probe informed development.

| Story | Probe | Matched forks | Predictions | First-pass errors |
|---|---|---:|---:|---:|
| Zork I | look | 0/21 | 0 | — |
| Zork II | look | 9/20 | 9 | 1 |
| Zork III | look | 126/126 | 5,642 | 0 |
| Zork III | score | 126/126 | 5,642 | 12 |
| Planetfall | look | 14/31 | 114 | 0 |
| Planetfall | score | 31/31 | 211 | 0 |
| Suspended | look | 11/71 | 15 | 0 |

The Zork I trace has no initial object-record collisions. Replaying a different action changes the observed world enough to leave the training set. Its result cannot support a generalization claim. The Zork II sample includes stochastic movement. The projection has no explicit RNG feature.

The Zork III learning goal is the ladder exit. For the Side Room search the solver receives only the access prefix, action vocabulary, goal and fitted key. It uses the book to pay the exit fee. Planetfall training targets the Courtyard. Search starts at the beginning with only west and wait and targets the Escape Pod. Plain world pruning exhausts both searches without reaching their goals. With the learned keys the searches take 11 and 9 commands respectively. The script verifies the final rooms in dfrotz.

On recheck the Zork II error was resolved with nine matches. Zork III's 12 errors affected ten forks. Every failed suffix began with AGAIN. The revised Zork III key replaced offset 8151, the low byte of the turn count, with offset 9161 in room 194. Its recheck made 2,494 correct predictions from 68 matching prompts. Ten of those prompts had been added to training. The coverage loss matters when evaluating the result.

To test the effect of parser history, expand each AGAIN in this specific wall sequence into its prior explicit command and repeat the same score probe. This substitution is specific to this route. In general, repeating an input can resolve pronouns differently.

```sh
cd target/oracle
awk '$0=="again" {print last; next} {last=$0; print}' puzzle >expanded
for path in puzzle expanded; do
  ../release/invisisolver ../zork3.z3 --refine=score 'you exit the puzzle' "$path" >"$path.score.json"
  jq '.refinement | {rooms, holdout, rechecks}' "$path.score.json"
done
```

Expanding AGAIN preserved the ladder exit in dfrotz. The room 194 key then needed five selected bytes instead of twelve. The first score probe matched all 126 prompts and correctly predicted all 5,642 tested continuations. The reduced key also found the same 11-command Side Room route. These are sample-specific results. A different wall layout or verb can expose additional dependencies.

# Equality saturation and VM time

The experiment asks whether countdown transitions can be recovered from SSA and executed at the right point in a search. The [five-minute reference](budget.md) collapsed successive waits before the first Planetfall hatch opening. The new model uses the same commands and goals. Only the timer rows are added to the model. The native candidate combines word normalization, a refined state key and additional wait edges, so the comparison cannot isolate the contribution of any single component.

## Inspect an equation

```sh
target/release/invisisolver target/zork1.z3 --ir --handlers --equations \
  | jq '.equations[] | select(.site == 39119)'
```

The [IR](ir.md) view binds arguments at direct calls, substitutes default locals and follows a pure prefix of global assignments through the entry block. A memory read uses the latest same-slot store strictly before its SSA load. Unsupported writes and calls end the prefix. Unresolved caller values keep symbolic names local to the call site. Compare records only within their call context.

For example, at Zork I call 39119 the helper adds property 13 of its caller's object argument to the score. After reading through the write, the subsequent test becomes

```text
(= (select mem 1) (bvsub 350 (property@39111 arg0 13)))
```

Here `mem` denotes helper entry globals. The property was read at PC 39111. This is a precondition for the equality, independent of branch polarity. It exposes a symbolic score update. The frozen command planner still needs object bindings and one-time award constraints to schedule the remaining points.

## Derive a wait edge

1. Recover the dispatcher from a callback table load and in-place countdown subtraction on the same SSA row. Find the enabled, countdown and callback columns, cursor stride and loop bound. Read the table base at the first prompt. Retain space for rows armed by future events.
2. Recover the nominal wait decrement from a wait-handler assignment or the number of clock calls in a counted loop. Normalize the expiration comparison to a signed post-update threshold. Ambiguous dispatch or wait steps yield no timer model.
3. Lower each candidate recurrence to a functional store, subsequent load, repeated update and signed comparison. The native `egg` graph retains equivalent forms from [the shared word equations](../src/ir/word.rules). Extract the form `x + n * (-step) <= threshold`. Z3 checks the equations over 16-bit arrays and words, including the base case and induction step of the constant-stride recurrence. The proof applies to the pure update. VM callbacks can invalidate the assumption of a constant stride.
4. For a positive signed countdown, positive signed decrement and nonnegative threshold, the first crossing is `max(1, ceil((x - threshold) / step))`. Up to that crossing the subtraction stays in signed range. Negative timers can trigger recurring callbacks and do not supply a future crossing. Keep exact active row identities, callback words and countdown values in the state key. This is a refinement of the existing projection, without a proof of full prompt equivalence.
5. Use the earliest crossing as a proposed sequence of waits. Restore the prompt and execute every input in the VM, charging each against the same deadline. Interrupt on an inconsistent positive countdown, changed active registration, early callback or termination. Retain the ordinary one-step wait option. Give the first retained firing of each callback queue priority. Recompute the next proposal on expansion. Other intermediate effects are not predicted.
6. Independently replay the first verified callback with a parent or attribute change. For an exit witness, require the predicted destination to match the VM and the same direction to leave the room unchanged immediately before the event. These diagnostic paths are separate from the selected trace used for scoring.

## Reproduce the comparison

Prepare the release executable, study environment and original [timed search](budget.md), including the private scoring fixtures. Preserve the original inputs in `target/deadline`. The baseline models are read without consulting their plans or demonstration data. Use a fresh candidate directory.

```sh
set -e
umask 077
out=target/saturation
mkdir -p "$out"
cp target/release/invisisolver "$out/solver"
for game in planetfall zork1 suspended; do
    python -m tools.timer_input target/$game.z3 --solver "$out/solver" >"$out/rows-$game.json"
    jq -c --slurpfile rows "$out/rows-$game.json" '.timers=$rows[0]' \
        target/deadline/$game.json >"$out/$game.json"
done
python -m tools.budget_run "$out/panel" "$out" --solver "$out/solver" --seconds 300
python -m tools.time_audit "$out/panel" --solver "$out/solver" >"$out/comparison.json"
python -m tools.budget_score "$out/panel" --solver "$out/solver" >"$out/arms.json"
jq '.arms,.eqsat.planetfall.time' "$out/comparison.json"
```

The first ledger compares the bidirectional candidate to the frozen bidirectional reference. The second compares both current arms. `temporal_splits` counts newly retained variants of a previously seen projection. `macros` counts started multi-wait proposals. `wait_probes` counts inputs attempted on proposed edges, including one-step crossings. `boundaries` counts predicted callback entries actually observed on a prompt-producing edge. `divergences` counts interrupted or mistimed predictions. Early callback entries can count in both. The solver keeps the real prompt on a mismatch.

## Five-minute results

The reference is revision `e29ad66`. Each arm had 300 seconds per story at seed 1. Depth is the maximum search depth. Matches count complete demonstrated object changes on the selected replay. The table compares bidirectional runs.

| Story | Reference depth | Candidate depth | Reference matches | Candidate matches | Observed boundaries | Divergences |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Planetfall | 8 | 12 | 0 | 1 | 11,727 | 128 |
| Zork I | 25 | 25 | 0 | 0 | 0 | 0 |
| Suspended | 18 | 18 | 0 | 0 | 9,411 | 4 |

Planetfall reached a hatch change after eight waits. In a separate replay, `ccw` then entered the escape pod (room 167). With seven waits the same command left the player in place. The selected replay matched one of 260 demonstration events and covered one reference location. Both current arms obtained that match. The extra timer distinctions cost memory. Planetfall peak usage rose from 583,332 to 851,236 KiB.

Suspended produced callback entries without a recorded parent or attribute change on newly retained boundary states. Zork I attempted no predicted wait edges. Neither result demonstrates progress toward a victory. No candidate reached a terminal target or satisfied a complete regressed conjunction. Both timed ledgers and both protected suites returned `retain` with no gains or losses. The candidate remains experimental.

A useful control would keep the same timer rows and vary the state key, wait edges and callback priority independently. For the planner, measure whether it keeps a verified exit reachable in the selected plan and can chain that exit to a second event.

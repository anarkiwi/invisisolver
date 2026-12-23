# Predicting a command from one prompt

Freeze a [transition fidelity report](fidelity.md) for each story. Use the same story files, commands, seeds and isolated alternate commands throughout the comparison. Run with the release build and keep all reports private.

```sh
set -e
umask 077
for game in planetfall zork1 suspended; do
    python -m tools.compose_audit target/$game.z3 target/fidelity-$game.json >target/composed-$game.json
    jq '.seeds[].counts' target/composed-$game.json
done
```

The audit verifies the story digest and checks mainline field deltas against a fresh replay. Each prediction starts with the [preceding prompt](ir.md#command-paths), including table bytes and random state. The frozen report supplies both commands and the scoring labels. The evaluator lifts indirect targets as predicted calls resolve them.

For each binding the evaluator runs the action dispatcher, follows calls and branches on shared memory, then resumes the parser at the single-action loop exit. A handler can suppress a grammar action. A helper can inspect a sibling link just changed by another call. Scheduled routines see the updated queue. The report retains ordered calls, write sites, callback sites and final named changes for each alternative.

## Frozen comparison

The reference is bdf068b. Each cell gives exact predictions on turns with a changed parent or attribute, followed by the number of such turns. Suspended has identical counts on seeds 1, 2, 3 and 42. The other games use seed 1.

| Story | Reference | Composed | Alternate reference | Alternate composed |
| --- | ---: | ---: | ---: | ---: |
| Planetfall | 65/260 | 221/260 | 11/72 | 70/72 |
| Zork I | 82/390 | 374/390 | 5/248 | 242/248 |
| Suspended per seed | 2/56 | 38/56 | 0/43 | 37/43 |

The reference unions candidate effects. Composed `exact` requires at least one binding, completion of every retained path and agreement of every path with the entire observed object delta. No previously exact changed turn was lost. On alternates with no object change the composed union predicted changes on 10 Planetfall, 25 Zork I and 6 Suspended turns per respective seed.

* `possible` accepts one complete matching alternative. Planetfall reaches 237/260 under this criterion. Inspect competing bindings before adding effects.
* Object and event confusion counts union all paths including unfinished prefixes. Event matches require the callback routine and object write instruction to agree. Planetfall matched 113 of 118 mainline sites with two extra predictions.
* `full_exact` also requires all reported named changes including parser globals and object links on turns with a nonempty field delta. Only 14 Planetfall, 2 Zork I and zero Suspended mainline turns matched per seed. Raw table stores affect execution but do not independently emit named changes.

Among the 39 missed Planetfall turns, 16 had no binding and 6 reached another input request. Of the remaining completed predictions, 13 had multiple alternatives and 4 had one. A regression test isolates the bedistor repair by varying socket occupancy and cube damage while holding the command fixed.

The parser approximation assumes successful single-action dispatch, prefers nearby objects for ambiguous nouns and uses the panel player identity for unaddressed commands. Further input, unsupported operations and exhausted instruction budgets leave a gap. The audit restores VM state at every prompt. Multi-turn state propagation and autonomous command discovery remain untested.

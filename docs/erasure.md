# Recover commands, effects and order together

Can surviving prerequisites and terminal goals identify missing actions? Start from the [assisted panel](ir-panel.md) and select the transfers, toggles and redirects identified by the [guarded action compiler](actions.md#guarded-outcomes). The reference has 121 such operators across three inventories. The 322 simple movement rules stay in the model.

## Run

Use the release solver, private panel output and [study environment](stoneburner.md). Use a fresh directory after changing inputs.

```sh
set -e
umask 077
export RAYON_NUM_THREADS=2
out=target/erasure
mkdir -p "$out"
for game in zork1 planetfall suspended; do
    panel=target/panel/$game
    python -m tools.erasure_study "$out/$game" "target/$game.z3" \
        "$panel/recover.rules" "$panel/recover/evidence.json" \
        --singles >"$out/$game.json"
    jq '.decisions,.groups' "$out/$game.json"
done
tests/operator-losses.sh "$out"/{zork1,planetfall,suspended}
```

Each Stoneburner ledger freezes one release, its seeds, trial limits, solver, interpreter, tools and deletion sets. `joint` removes all selected rules together. The other cases remove one class at a time. Suspended has one class so its joint case covers that class. The optional `--singles` includes one case per selected rule and seed. Aggregates count each seed separately. Use one seed for inventory counts.

## Information boundary

The evaluator uses command text and actor locations to select deletions. It erases the entire rule including its context, timing, effects, and every incoming and outgoing edge. It densely renumbers surviving rules and removes demonstration metadata. A path through an erased rule leaves no bypass edge. The [older single-operator experiment](operators.md) preserved that path.

The recovery function receives the surviving model, the opening state, the goal and the story with its compiled IR. It receives no withheld IDs, class labels, original positions, number of gaps, winning commands, later prompts or source code. The retained commands, effects, locations, relative ordering and assisted goal still supply substantial information.

* **Travel.** Balance room arrivals and departures for each actor. Match unresolved entry demands to disconnected exits using binary directions and possible callback destinations. Require a complete, unique, acyclic pairing. Ambiguous visits and addressed movement can remain unresolved.
* **Order.** Reconnect location guards to sole producers, discarding proposals involved in cycles. Find missing object values between comparable writes, starting with the opening state. Locate the object through enclosing parents. Constrain a generated producer after its prior writer and before its consumer. A unique entry or departure can bound the visit.
* **Terminal parents.** Resolve explicit object-to-actor goals using the story's labels and active actors. An exchange handler can move a replacement to the direct object's former parent while transferring that object to the actor. Match the paired writes to a callback containment test and a retained acquisition of the replacement. Generate both nouns and their modifiers from the dictionary. This is a candidate pattern. Instruction order and containment tests alone do not establish path feasibility.
* **Verification.** Run the native scheduler from boot with the intact trial budget, then replay each proposed win independently in dfrotz. Suspended retains its assisted repair target and symbolic reset. The experiment leaves search policy unchanged.

## Interpret the ledger

The target `learned` counts surviving supplied operators. Both deletion and recovery reduce this count by construction. A nomination still requires preserving verified wins and protected work. The aggregate decision covers the whole ledger. Inspect paired results for each case.

```sh
dir=target/erasure/zork1
study=$(jq -er .study "$dir.json")
stoneburner --db "$dir/study.sqlite" explain "$study" recover --coordinate joint-s1 solved
jq '.native.after["joint-s1"].diagnostics' "$dir/recover/evidence.json"
```

* `components` counts disconnected pieces of the dependency graph, ignoring edge direction. `terminal_closure` counts terminal operators and all their ancestors. It is null for the relational objective where native regression selects goal producers.
* `commands` counts exact command strings with multiplicity. `effect_only` counts location-compatible actions whose proposed final facts are a nonempty subset of a withheld result. This allows aliases and partial effects. It is also the diagnostic `restored` metric.
* `effects` requires a matching command, locations and fixed changes, including prior values. For alternative outcomes, one compatible alternative suffices. Each occurrence can match once. `recovered_edges` credits direct incident edges only when the corresponding operators are uniquely determined across maximum matchings. Duplicate visits and aliases can score zero despite a verified win.
* `rescued` and `lost` compare recovery to deletion. A surviving win with no new operator gives no evidence of command discovery. A trial limit leaves alternatives unexplored.

## Development results

The joint intervention lost all six assisted wins. All three Stoneburner ledgers blocked both deletion and recovery. Count the Suspended inventory once for the structural results below.

| Release | Removed | Proposed | Matching final facts and location | Direct edges credited / erased | Verified joint wins |
|---|---:|---:|---:|---:|---:|
| Zork I | 83 | 5 | 4 | 0 / 179 | 0 / 1 |
| Planetfall | 25 | 4 | 4 | 0 / 47 | 0 / 1 |
| Suspended | 13 | 3 | 3 | 2 / 29 | 0 / 4 |

Zork I went from 34 disconnected pieces to 24. Only six operators were in the terminal dependency closure both before and after reconstruction. Search exhausted its choices at depth five. Planetfall went from seven pieces to five and its terminal closure grew from 15 to 55. No relevant rule was enabled at boot. Suspended recovered the camera pickup and both cable exchanges. All four seeds reached depth 15 and exhausted the 2,556-trial budget. The exchanges alone did not restore the necessary preparation.

The redirect-only intervention restored both affected games. Two indistinguishable Zork I visits prevented unique edge scoring. Planetfall used a different direction alias. The independent VM verified both wins. Neither the transfer-only nor toggle-only intervention recovered a full game.

### One deletion at a time

The same procedure ran 160 single-rule cases. Suspended contributes four seeds per operator.

| Release | Cases | Wins after deletion | Wins after recovery | Newly recovered wins |
|---|---:|---:|---:|---:|
| Zork I | 83 | 1 | 23 | 22 |
| Planetfall | 25 | 0 | 2 | 2 |
| Suspended | 52 | 0 | 12 | 12 |

Of the 159 lost wins, 36 returned. All 36 involved a generated action with matching location and final facts. Among the remaining 123 failures, 82 had no proposed action, one had an incompatible proposal and 40 had a compatible proposal that failed to restore a win. The one win that survived deletion also survived recovery.

The surviving rules often provide no explicit consumer for a missing effect. Deleting a producer and its consumer together can erase the very fact used to reconstruct the producer in isolation. The next experiment should derive additional preconditions from handler paths and measure how many detached actions become necessary for a terminal goal. These development results do not support extrapolation to a percentage of full automation.

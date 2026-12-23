# Full-game IR ablations

Use the three [development games](corpus.md). Leave transfer and reserve stories out of hand selection. Each study covers one story release. Suspended's seeds share a sampling unit.

## Run

Prepare the release solver, story fixtures and [Stoneburner environment](stoneburner.md). Install jq, Perl and dfrotz 2.54. The scripts expect `/usr/games/dfrotz`. Run from the repository root with Python dependencies active.

```sh
export RAYON_NUM_THREADS=2
tests/ir-panel.sh target/panel
jq '.arms, .measurements.recover, .repairs.recover' target/panel/zork1.json
study=$(jq -r .study target/panel/zork1.json)
stoneburner --db target/panel/zork1/study.sqlite explain "$study" recover --coordinate seed-1 learned
```

## Files and replay

Each game directory contains the exported operator model in `recover.rules`, the ledger in `study.sqlite` and paired witnesses in `recover/evidence.json`. The sibling JSON file holds the study decision. Keep all artifacts private. Use the saved model for [ordering experiments](constraint-ablation.md).

Repeat with the same directory to resume. Each ledger freezes input hashes, seeds, framework version and metric roles. Resume validates earlier evidence and can reuse the reference measurements if removal finished before interruption. Inspect any active reservation before continuing. Use a fresh directory for changed sources, binaries or fixtures.

The [Jericho game information](https://github.com/microsoft/jericho/blob/aa11f7724523e53a5f10adfd31089d8de8ff67d9/jericho/game_info.py) and [Planetfall walkthrough](https://www.ifarchive.org/if-archive/infocom/hints/solutions/planetfall.step1) are fetched and checksum checked by the fixture scripts. Suspended uses the [regression fixture](regression.md).

The control uses demonstrated operators. The removal arm checks for missing goal producers before scheduling. Its zero trials record a structural miss. Stoneburner directs the recovery arm at those losses. Native regression runs in a fresh interpreter with just the exported rules. Successful schedules must also reach the ending and score or rank markers in dfrotz.

* `solved` protects independent verification on every case. `length` and `executed` protect commands and native scheduler trials on paired wins. Trials exclude fixture preparation, symbolic work and final replay.
* `learned` targets fewer retained demonstration operators. Each timed leg counts as one retained waypoint. Its intermediate transitions count as generated. `edges` counts retained prerequisites. `restored` counts synthesized operators. These counts refer to the selected intervention, so avoid comparing their absolute values across games.
* The native witnesses record the ending, missing producers, generated exchange sites or the longest dependency chain. Inspect `recover/evidence.json` under each story directory. Nomination is development evidence only.

## Hand-selected boundaries

**Zork I.** Stop training when the score handler opens the barrow via global 107. Use the enabled room graph for the shortest route to room 244. Bind WALK and its direction in the lifted room handler and require reachability of output PC 43093. The ending leaves the map alone.

**Planetfall.** Stop before operating the final lift in room 113. Require the three repaired systems at the successful output in the cryo anteroom. The hand slice binds the button verb, uses the registration delay and the wait routine's tick increment to schedule the callback, then composes the callback with the conditional exit. Z3 checks the destination and the repair guards. The slice assumes the callback fires as scheduled. The button noun and handler roots are hand selected.

For these two games the control uses the original movement operators and ending. The candidate gets a physically truncated training file. Rebuild a fixture or solve it separately from the repository root after running the study.

```sh
python -m tools.panel target/planetfall.z3 target/example.rules --train target/ablation/planetfall.prefix
python -m tools.panel target/planetfall.z3 target/example.rules >target/example.json
jq -r '.commands[]' target/example.json | /usr/games/dfrotz -m -p -s 1 target/planetfall.z3
```

Collapse consecutive moves matching static exits into legs with fixed endpoints and duration. Keep arrivals that change a destination attribute as waypoints. Backward reachability over rooms and remaining steps regenerates the intermediate movements. The graph can include inaccessible exits. The native planner checks actual arrivals and can reject the chosen route. It cannot currently ask the route generator for an alternative. In Zork I, omitting first visits changed the thief's later handling of the trunk.

The compiler keeps the order of movement and opaque actions. It allows independent local object changes to commute and retains dependencies on conflicting writes. It then sorts operators by command and exports the prerequisite graph. The planner tests the proposed order in the VM. The experiment retains most puzzle actions, timings, waypoint order and substantial information about the solution. The longest chain in the expanded graph measures this constraint.

**Suspended.** The reference and recovery arms use the [symbolic reset solver](regression.md#hand-pruned-ir-experiment). Remove the two learned cable exchanges, their commands, effects and incident prerequisites. Match each required wire to its object handler, room, pickup and travel. Bind the actor and objects in the SWAP handler, skip its message call, and evaluate both parent changes and the wire global write. Generate the command from the grammar and dictionary. Actual execution checks the proposed exchange. The selected slots, properties, handler and output site are release specific.

The joint scheduling experiment requires acquiring both parts before either installation. To measure independent exchanges instead, run the following in a separate study.

```sh
python -m tools.repair_study target/independent >target/independent.json
```

## Development results

| Release | Seeds | Retained operators | Commands | Scheduler trials | Independent result |
|---|---|---:|---:|---:|---|
| Zork I | 1 | 396 → 265 | 396 → 393 | 729 → 726 | 350/350, inside the barrow |
| Planetfall | 1 | 334 → 275 | 334 → 334 | 4,342 → 4,342 | 80/80, promotion |
| Suspended | 1, 2, 3, 42 | 67 → 65 | 57 → 57 | 2,556 → 2,556 | Rank 1 on each seed |

The removal arms had no goal producer. The joint Suspended model and the two single-player recoveries earned development nominations. The separate Suspended recovery without the pickup barrier won on every seed but increased trials to 2,738 and was blocked. Keep the pickup barrier experimental. No confirmation or promotion has been performed.

The reconstructed Zork I model had a longest chain of 370 actions and Planetfall had 307. A timed leg still specifies its endpoints and duration. The current evidence establishes that the same native scheduler can execute all three assisted models. It leaves independent discovery of puzzle actions, milestones and deadlines open.

See [Ordering constraints in assisted plans](constraint-ablation.md) for location recovery and replay-verified changes to action order.

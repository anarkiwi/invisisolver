# Ordering constraints in assisted plans

Run the [development panel](ir-panel.md) first. Each game needs its exported `recover.rules` and independent replay evidence, including Suspended. Regenerate older panels that lack this export in a fresh directory. Use the same private storage, releases, training seeds, interpreter and Python environment.

```sh
tests/constraints.sh target/panel target/constraints
jq '.arms, .measurements.recover' target/constraints/planetfall.summary
```

Each study compares the recovered model from the development panel against two models with the same operators, effects, locations and goal. The target is the number of supplied prerequisite edges. Measure commands and native trials only on paired wins. A native failure without a final work count is censored. The command-line tool records diagnostic output for exhaustion and propagates unexpected worker errors.

## Separating compression from relaxation

A location guard requires an actor to be in a specific room. Index modeled moves and travel arrivals by actor and destination. If the location does not hold at the boot prompt and only one other operator can establish it, infer that producer as a predecessor. This assumption is restricted to the modeled producers. Changes to incidental objects can come from timers and autonomous characters.

Check that the inferred edges preserve the original reachability relation. Compute the transitive reduction and strip the inferred edges. The removal arm sends those remaining edges directly to native regression. This also tests which operators the planner can still reach when regressing from the terminal rule. The recovery arm independently derives location edges from the stripped model and the initial prompt. Keeping the same reachability relation means the same constraints can be represented more compactly. It does not increase the number of legal schedules.

To run only the representation experiment, omit the intervention file.

```sh
python -m tools.constraint_study target/location-order target/zork1.z3 target/panel/zork1/recover.rules
```

The full experiment also probes direct precedence relations between different stationary commands at the same location with disjoint observed object writes. Move one command past the other while respecting the remaining identified prerequisites. Replay the entire modified sequence in dfrotz at training seed one. Remove only relations whose individual reversals preserve both a verified win and the modeled object writes. Rebuild the graph from its reachability relation with these pairs removed. Removing an ordering constraint can require more immediate edges to preserve other constraints.

The native planner then searches the combined model in a new interpreter. The training replays are diagnostics and are excluded from native scheduling work. Inspect the pair records, the number of ordered pairs, the longest chain and the scheduler trials together. The expanded graph can differ in size from the supplied graph.

## Diagnose a work regression

Run each eligible reversal separately. The script combines only nominated pairs and evaluates the combination in its own ledger. The `combined.json` report is produced when at least one pair qualifies.

```sh
tests/isolate-orders.sh target/constraints planetfall >target/isolated.jsonl
jq '.arms.recover, .measurements.recover' target/constraints/isolated/planetfall/combined.json
study=$(jq -er .study target/constraints/planetfall.summary)
stoneburner --db target/constraints/planetfall/study.sqlite explain "$study" recover --coordinate seed-1 executed
```

## Development measurements

| Story | Supplied edges before and after location recovery | Reversal probes | Individual wins | Wins preserving effects |
|---|---:|---:|---:|---:|
| Zork I | 471 → 383 | 3 | 0 | 0 |
| Planetfall | 365 → 311 | 31 | 12 | 10 |
| Suspended | 71 → 52 | 8 | 0 | 0 |

Location recovery alone kept the order, solution length and trial count on all six cases. The unassisted removal arm could no longer schedule the goal in any case. The edge counts start with the native expanded rule model, including regenerated travel, so they differ from counts of retained demonstration dependencies in the panel.

### Planetfall scheduling cost

| Model | Supplied edges | Ordered pairs | Longest chain | Trials | Decision |
|---|---:|---:|---:|---:|---|
| Reference | 365 | 55,559 | 307 | 4,342 | Baseline |
| Location recovery | 311 | 55,559 | 307 | 4,342 | Nominated |
| Recovery and ten removals | 315 | 55,549 | 302 | 11,894 | Blocked |
| Recovery and three removals | 313 | 55,556 | 305 | 4,342 | Nominated |

All four models won in 334 commands. Seven single removals increased trials. The other three relaxed the order of firing and discarding the laser, pressing the white and red buttons, and wearing the mask and pressing the white button. Together they cost two more supplied edges than location recovery alone. The nomination compares against the original reference. Training and evaluation share seed one, so the result still needs independent confirmation.

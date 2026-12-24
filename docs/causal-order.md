# Ordering puzzles from observed state

The [ordering experiment](../tools/order_ir.py) asks two questions. Can a solver recover a winning sequence after removing explicit ordering edges between blocks? Does every inferred edge express a real puzzle requirement? The five guided stories support reconstruction, and successful swaps disprove some of the inferred requirements.

## What is supplied

The compiler executes each [guided plan](plan-ir.md) on seed 1. It keeps its operations, their grouping into routines, control flow, retry boundaries, internal command order and the block containing the winning transition. It schedules siblings within the main routine and follows terminal retries into their called routines. Guide spans split on returns to their destination room. Suspended splits at individual guided inputs. Checks and captures stay with their producer. Markers recover the boundaries of successful attempts after rollback.

A scope is one such group of siblings. Nested scopes overlap, so the 121 blocks across eight scopes are not 121 independent puzzles. The experiment supplies one occurrence of each block, including optional work from the example. It does not infer which blocks to omit or invent missing operations.

## From reads to constraints

`--ir --trace-only --trace=FILE --accesses` reports dynamic byte offsets for mainline inputs read before a write and all writes in each turn. The compiler combines turns, removes reads of bytes already written in the block and maps observed values to changing parent links, properties, attributes, global 0, plan globals and callback counters. Score and turn slots 1 and 2 are excluded. A byte read can cover several attributes. Timers and autonomous actors can still reveal incidental order.

The [scheduler](../tools/causal_order.py) receives a starting state and an unordered map of opaque IDs to observed input values, net changes and a terminal flag. It receives no original ranks, commands or prerequisite edges. Z3 assigns distinct ranks with the terminal operation last. Each required value must hold initially or have an earlier producer. For each producer, every conflicting write must precede that producer or follow the consumer. All requirements hold together. This represents alternative producers and destructive interference for the observed paths. It cannot predict unobserved branches.

To find mandatory pairs, intersect precedence relations from satisfying schedules. Ask whether any edge of the current transitive reduction can be reversed. Each witness removes at least one pair. An unsatisfiable query proves the remaining pairs under the model. The audit records covers, producer alternatives, threats and contracts.

## Development results

| Story | Scopes | Blocks | Adjacent swaps tested | Swaps that won | Blocks moved together |
| --- | ---: | ---: | ---: | ---: | ---: |
| Planetfall | 1 | 5 | 3 | 0 | 0 |
| Suspended | 1 | 71 | 69 | 31 | 30 |
| Zork I | 3 | 21 | 15 | 2 | 2 |
| Zork II | 2 | 11 | 7 | 0 | 0 |
| Zork III | 1 | 13 | 11 | 0 | 0 |

Parents alone force 2,670 of 2,680 within-scope pairs. Adding object attributes and properties forces all 2,680. Adding the selected globals and timers yields the same order. In Planetfall, the lift consumes global 117 from communications and globals 55 and 59 from course control and defense. The room boundaries also chain all five blocks together. Moving a repair independently would require changing the navigation around it.

The compiler swaps adjacent nonterminal blocks of seed 1 commands in dfrotz, holding the rest of the input fixed. Of 105 swaps, 33 win, 71 miss the required ending and one triggers a dfrotz stack overflow when communications precedes the escape pod. A failed replay cannot prove necessity. A win refutes necessity for that example.

The optional relaxation selects a maximum set of disjoint winning swaps between single route or command operations in each chain. It tests the combined plan in the native VM and dfrotz and splits failed batches. It keeps checks and bindings in place. The two evaluations use seeds 1–100 per story, including the compilation seed.

* **Strict** recovered identical commands, wins and probe counts in all 500 pairs. Stoneburner retained it.
* **Relaxed** changed commands in all 200 Suspended and Zork I cases. All 500 still won with unchanged command counts. Stoneburner blocked it on Zork I seed 51. Both plans issued 444 retained commands. Probes rose from 1,346 to 4,334 and rollbacks from 49 to 445. The [reproducer](../tests/tools.rs) is `reordered_excursions`. This remains an experiment.

## Reproduce

Install the five guides and [Stoneburner environment](stoneburner.md). Save the release solver from `4c85ca2` as `target/reference` before rebuilding. Use fresh private directories.

```sh
umask 077
python -m tools.order_ir target/ordered
python -m tools.order_ir target/reordered --relax
python -m tools.plan_study target/ordered-study --baseline-solver target/reference \
  --plans target/ordered >target/ordered-study.json
python -m tools.plan_study target/reordered-study --baseline-solver target/reference \
  --plans target/reordered --outcomes >target/reordered-study.json
jq '{arms,summary}' target/{ordered,reordered}-study.json
jq '.games.planetfall.main | {order,full,swaps}' target/ordered/audit.json
```

The default comparison protects exact command identity. `--outcomes` protects wins, command count and probe count while reporting lexical differences separately. Both require independent endings. Compilation, intervention runs and independent verification are outside the probe counts. Keep generated plans, traces, audits and ledgers private.

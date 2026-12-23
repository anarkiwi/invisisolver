# Shared planning IR

Five guided policies use [one executor](../src/guided/plan.rs). Each JSON file specifies decisions, event conditions and ordered spans of a separately supplied walkthrough. The [game adapters](../src/guided.rs) handle story identity, guide syntax and victory checks. These experiments still require human solutions. The executor does not infer puzzle dependencies from Z-code.

## Inspect and edit

With the [Planetfall fixtures](planetfall.md) installed, export a plan, inspect its escape sequence and replay it from a fresh game.

```sh
umask 077
solver=target/release/invisisolver
guide=target/oracle/planetfall.step1
"$solver" target/planetfall.z3 --planetfall "$guide" --show-plan >target/pod-plan.json
jq '.pod' target/pod-plan.json
"$solver" target/planetfall.z3 --planetfall "$guide" 3 --plan=target/pod-plan.json >target/pod-win.json
jq '{score,plan_stats,colors,milestones}' target/pod-win.json
```

The same options work with [the other four guides](guided.md). Use trusted local plans. Both modes validate the graph rooted at `main`, rejecting cycles, unreachable or missing routines, empty choices, zero attempts and invalid route bounds. Execution checks bindings as it encounters them.

## Plan format

Each routine is an array of steps. For example, Planetfall waits for a particular object attribute before entering the escape pod.

```json
{"until":[{"attribute":[182,11]},1000,[{"command":"wait"}]]}
```

| Step | Effect |
| --- | --- |
| `call`, `mark` | Run a named routine or record a milestone. |
| `route [start,end]` | Issue a zero-based, half-open span of guide commands. |
| `guarded [start,end,test]` | Check the test after every command in the span. |
| `command` | Issue text with optional substitutions such as `${COLOR}` or `${code:0:3}`. |
| `bind [name,expr]`, `label [name,expr,table]` | Save a number or its table entry as text. |
| `lookup [expr,table]` | Issue the command selected by an integer key. |
| `capture [name,pattern]` | Extract text at the `{}` placeholder from the last response. |
| `require [test,reason]`, `if [test,then,else]` | Reject a failed condition or select a block. |
| `until [test,limit,body]`, `repeat [expr,cap,body]` | Test before each iteration or evaluate a capped count once. |
| `choose [blocks…]`, `retry [attempts,body,between]` | Try alternatives in order or run a recovery block between attempts. |

Expressions read integers, `room`, `turn` (retained command count), `score`, `global`, `parent` or a numeric `var`. Use `add` for an offset and `word [base,index]` for a big-endian word at base + 2 × index. Tests include `won`, `ended`, `text`, `attribute`, `parents`, `in`, `eq`, `ne`, `lt`, `le`, `any`, `all` and `not`.

Routines share bindings. A rejected attempt restores the VM including random state, output, commands, victory state, bindings and milestones. Probes and rollback counts include discarded work. A VM command failure can reject an attempt. An unbound variable aborts execution.

## How much knowledge remains?

| Plan | Guide positions used | Instructions | Predicate leaves | Bindings | Order edges | Retry sites |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Planetfall](../src/guided/planetfall.json) | 271/287 | 62 | 28 | 2 | 43 | 0 |
| [Suspended](../src/guided/suspended.json) | 66/66 | 11 | 2 | 1 | 10 | 0 |
| [Zork I](../src/guided/zork1.json) | 393/396 | 22 | 16 | 0 | 14 | 2 |
| [Zork II](../src/guided/zork2.json) | 254/296 | 77 | 78 | 6 | 49 | 6 |
| [Zork III](../src/guided/zork3.json) | 225/273 | 76 | 30 | 2 | 55 | 2 |

The plans reference 1,209 of 1,318 parsed positions (91.7%). Each position counts once even if a loop reuses it or a branch skips it. Planetfall flattens eight sections, Suspended uses the first 66 numbered orders and Zork uses slash-separated commands. This measures dependence on guide content. It cannot tell how many executed commands the solver discovered independently.

`plan_stats` counts each reachable routine once, including both sides of branches. Each object in a parent test contributes a predicate. Order edges count adjacent steps in a block and omit ordering within guide spans. Binding sites include captures and labels. Command sites include direct commands and lookups. Lookup entries count keys in both kinds of table. Rollbacks are measured at runtime.

## Paired verification

Save the release binary from revision `dd1b391` as `target/plan-ir/reference` before rebuilding. Copy the new release binary to `target/plan-ir/candidate`. Use a fresh private study directory with the [Stoneburner environment](stoneburner.md) and all five fixtures.

```sh
umask 077
python -m tools.plan_study target/plan-ir/panel \
  --baseline-solver target/plan-ir/reference --solver target/plan-ir/candidate \
  >target/plan-ir/panel.json
jq '{arms,summary,differences}' target/plan-ir/panel.json
```

Compare commands and probes for seeds 1 through 100 per story and verify endings independently with dfrotz. Planetfall's old policy reports no separate probe count, so the adapter uses its command count. These development seeds exercise variation within five known solutions. They provide no evidence of transfer to unseen games.

## Recover travel from room properties

The [route experiment](../tools/route_ir.py) asks whether static exits determine the commands between two known rooms in a fixed number of turns. It runs each original plan once on seed 1. The guided report includes `guide_steps` rows of zero-based command index, guide position, room before and room after. Restoring a checkpoint removes discarded rows.

The compiler uses direction words and observed room changes to segment the trace. It splits at gaps in command or guide order and keeps moves without a corresponding static edge as barriers. That distinction matters for Zork I's cellar and Zork II's bank. An exit routine can move the player along an edge absent from the static model, making a different path appear unique.

Within a segment, reconstruction receives only the static graph, start, destination and duration. Each layer counts paths to each room, saturating at two. Parallel directions and paths merging en route preserve ambiguity. A unique path supplies new commands from the binary grammar. The compiler splits guide spans around them, preserving per-command guards. Ambiguous paths, missing edges and overlapping travel spans keep their guide references. Doors and conditional exits can have static destinations even when blocked, so independent replay still matters.

| Story | Guide positions before | Reconstructed | Remaining |
| --- | ---: | ---: | ---: |
| Planetfall | 271 | 67 | 204 |
| Suspended | 66 | 0 | 66 |
| Zork I | 393 | 102 | 291 |
| Zork II | 254 | 43 | 211 |
| Zork III | 225 | 23 | 202 |
| Total | 1,209 | 235 | 974 |

Of 107 reconstructed segments, 47 span multiple commands and account for 175 positions. The remaining 60 are single steps. Suspended's robot orders fall outside the player-room model. The largest unresolved category is ambiguity, with 86 spans covering 298 movement occurrences. Occurrences can repeat a guide position.

Against revision `5467728`, all five stories on seeds 1–100 retained identical commands, probe counts and independently verified wins. Seed 1 participates in compilation. The other 99 seeds per story test reuse of the same generated plan. The generated plans still depend on the example's timing, boundaries and puzzle order. The embedded plans remain unchanged.

Use a fresh output directory and keep generated plans and evidence private. The study freezes the generated JSON files and endpoint audit, and verifies the plan digest on each candidate run.

```sh
umask 077
python -m tools.route_ir target/travel
jq 'map_values({removed,retained})' target/travel/audit.json
python -m tools.plan_study target/travel-study \
  --baseline-solver target/release/invisisolver \
  --solver target/release/invisisolver --plans target/travel >target/travel-study.json
jq '{arms,summary,differences}' target/travel-study.json
```

## Resolve ambiguous travel with object changes

Pass `--effects` to [the route compiler](../tools/route_ir.py) to add the following passes. They consume the same seed 1 demonstration. The generated plans remain optional.

1. Group directions with the same source, destination, door and global condition. Prefer the shortest parser word and break ties alphabetically. A group describes one candidate transition. A direction can still trigger different game code, so replay must verify the choice.
2. [Regress arrival effects](../tools/route_effects.py) from the object state at the start of the following action. Intersect nonempty attribute sets written on arrival to find a shared room flag. Skip this pass unless exactly one bit survives. For each unresolved interval, require visits to rooms newly marked at its end and forbid arrivals in rooms still unmarked. Skip intervals that clear previously observed flags.
3. For Suspended, use the active robot after each guided input. Look backward from its next guided order and track only that robot's parent writes. Require movement on the starting turn and no movement on the next addressed turn. For a `go to` order, render the resulting destination from object labels and vocabulary. Preserve whether the command explicitly addressed a robot. The game handles the robot's travel between orders.

The backward search stores the current room and the set of required visits still outstanding at each distance from the endpoint. Every incoming edge satisfies the visit to its destination. Drop states with more outstanding visits than remaining turns and merge equal states, counting paths up to two. Emit a path only if the starting room with no remaining obligations has exactly one solution. Intermediate room order is withheld. The final object state comes from the demonstration and can include incidental changes that the next action does not require.

| Story | Positions left after static pass | Positions left with effects | Total regenerated |
| --- | ---: | ---: | ---: |
| Planetfall | 204 | 170 | 101 |
| Suspended | 66 | 52 | 14 |
| Zork I | 291 | 189 | 204 |
| Zork II | 211 | 135 | 119 |
| Zork III | 202 | 149 | 76 |
| Total | 974 | 695 | 514 |

Of 86 ambiguous spans, parallel exits explain 68 spans covering 198 positions. Arrival effects resolve another 13 covering 67 positions. The 14 generated robot orders are counted separately. The audit's actor duration counts movement turns, while each order replaces one guide position.

Five unresolved spans cover 33 positions. In Zork I the arrival model excludes the observed path at offset 131, flags clear at 167 and multiple paths remain at 191. In Zork II the journeys at 53 and 60 produce no new visit flags. These offsets refer to the parsed guides. Missing static edges and repeated intervals also retain their references.

### Verify effects and wins

```sh
umask 077
python -m tools.route_ir target/travel-effects --effects
python -m tools.plan_study target/effect-study \
  --baseline-solver target/release/invisisolver \
  --solver target/release/invisisolver --plans target/travel-effects --objects \
  >target/effect-study.json
jq '{arms,summary,differences}' target/effect-study.json
```

By default the study protects exact command sequences. With `--objects` it protects equality of the ordered object changes from boot and every subsequent prompt, including intermediate moves. It still reports exact command matches under `identical`. The comparison covers object changes, command counts, probes and independent dfrotz ending checks. Globals, parser output and hidden interpreter state can differ. The study excludes compilation and verification work from the solver probe counts.

On the five development stories with seeds 1–100, the generated plans won all 500 cases and matched the embedded plans' object changes, command counts and probes in every case. Every command sequence differed in at least one word. Stoneburner retained the candidate under the object comparison. The common solver binary came from revision `43ae354`. These results establish reuse across seeds for the same stories, with demonstrated endpoints and schedules still supplied.

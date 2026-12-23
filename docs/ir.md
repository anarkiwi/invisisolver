# Lifting V3 routines

Use trusted story files. Keep reports private because they include object names,
grammar, commands and decoded story logic.

```sh
z=target/release/invisisolver
"$z" target/planetfall.z3 --ir --handlers >target/handlers.json
"$z" target/planetfall.z3 --ir --routine=0xcc00 >target/action.json
"$z" target/planetfall.z3 --ir --handlers --trace=target/commands --seed=1 >target/events.json
jq '.trace | {timer_candidates, checks}' target/events.json
```

With no roots, the tool uses grammar actions and preactions. Each repeatable
`--routine` takes a hexadecimal byte address of a routine header. A trace adds
observed callees and uses one nonempty command per line with Frotz settings.
Add `--handlers` to include the grammar with explicit roots or a trace.
Turn zero runs through boot. Replay stops on early termination or a million
instructions within one turn.

## Replay without static analysis

Use `--trace-only` with `--trace=FILE` to check a schedule, inspect object changes or read the initial prompt from an empty file. It emits the same `version`, `story_sha256` and `trace` fields as the full report and skips routine lifting. Omit `--handlers`, explicit roots and other views.

```sh
"$z" target/planetfall.z3 --ir --trace-only --trace=target/commands --seed=1 >target/prompts.json
jq '.trace | {seed, turns: (.turns | length), mismatches: .checks.mismatches}' target/prompts.json
```

With `--trace-only`, pass `--forks=FILE` with one nonempty alternate per main command. The VM runs each alternate on a separate machine restored to the corresponding pre-command prompt. The `trace.forks` array omits boot and marks whether each outcome reached a new prompt. Fork checks are separate from mainline coverage and timers. The [transition fidelity benchmark](fidelity.md) uses this mode.

## Inspecting a specific effect

```sh
"$z" target/planetfall.z3 --ir --handlers --stats
"$z" target/planetfall.z3 --ir --routine=7b24 --explain=7e68
"$z" target/planetfall.z3 --ir --routine=7b24 --dot | dot -Tsvg >target/callback.svg
```

Choose one view. `--stats` counts lifted and opaque routines, surviving
instructions, effects, unresolved sites and summaries affected by them.
With a trace it also counts matched writes, unchecked instructions, mismatches
and observed timer candidates. Counts depend on the selected roots and seed.
A matching write validates only the checked bytes.

`--explain=HEX` selects an effect by instruction PC. Each containing routine
lists the effect, its guards, the value definitions and call results they
depend on. Add a trace to include a count of matching writes at that PC.
An absent count gives no evidence of execution. The example selects a
Planetfall callback. Its move requires a counter test and a containment test.

`--dot` graphs the selected routine headers, with labeled conditional edges,
definitions, effects and exits. Rendering the DOT text requires Graphviz.

`--equations` shows [helper argument substitution and equality saturation](saturation.md) for pure entry-block operations. Each record includes the call site, callee, instruction, original expression and extracted form.

## Reading the report

JSON addresses are decimal byte offsets. A constant in the first operand of
a V3 call remains packed, so multiply by two to locate its function.
Inputs and global slots are zero based. Each function contains basic blocks,
exits, branch tests, value definitions and effects. References index definitions
within the function. A global read carries its instruction address. A result
names the instruction that produced it. Phi arguments match predecessor PCs in
order, with the header standing for routine entry. Arithmetic wraps to 16 bits.
Signed operations interpret those bits as two's complement.

Guards name dominating test PCs and the required nonzero value of each predicate.
They give necessary branch outcomes. They can omit alternative paths and do
not prove reachability. Summaries union possible effect sites across calls.
When every represented return agrees on a constant or formal parameter,
the caller substitutes the result and folds dependent expressions. Omitted
parameters take header defaults. Calls retain their effects.

Inspect `opaque` for failed routines and `unknown` in each summary for incomplete
effects. Indirect calls remain open even when a replay supplies known targets.
The analysis does not reconstruct arbitrary memory aliases or computed jumps.

## Memory and control flow

`memory` indexes routines by header. Version zero means memory on entry.
A write points to its input version and to an effect by index. Each phi input
pairs a predecessor's last PC with the incoming version. A null predecessor
represents entry into a loop header. Reads list their input version and
the nearest potentially aliasing writes along each path in `clobbers`.

The alias model distinguishes globals, attributes, object links, properties
and byte ranges. Unknown table addresses may overlap any field. Calls, input,
output and opaque instructions act as barriers. A global read folds only if
all reaching writes store the same constant to that slot. Folding removes
infeasible constant branch edges, unreachable blocks and obsolete phi inputs.
The report contains surviving expressions. Other predicates can still be
correlated in ways this analysis misses.

## Events and planning

A timer candidate connects an observed indirect call to a global increment or
decrement and a comparison in its frame. Inspect the corresponding turn's
counters, comparison operands, next PCs and object changes. Each counter lists
verified `subsequent_writes` by instruction PC while that counter remains
tracked in the same callback frame after a comparison. Look up those PCs in
the function’s guards to distinguish branch dependencies from execution order.
The report includes the table address when a word load immediately supplies
the call target. A candidate
can be an ordinary counter. Replay alone cannot establish that waiting is
necessary or sufficient.

The checker lowers individual instructions with concrete operands and compares
predicted writes at the next VM instruction. It checks selected globals, table
writes, attribute bits and object parents. It does not validate every object
link, control path or propagated summary. Inspect unsupported opcode counts
alongside mismatches.

Every trace turn includes ordered `writes` for object moves, removals and
attribute sets or clears. Each record carries the instruction PC, object,
field, observed values before and after, and nearest active indirect call.
The callback can be an ordinary verb handler. A field is `parent` or a
zero-based attribute number. Removal has parent zero. An idempotent write
still appears. The [action audit](actions.md#guarded-outcomes) folds these
records and checks the result against prompt memory.

The causal planner uses IR summaries for object moves. Both subgoal policies
query IR for computed exits and attribute writers. `--subgoals` uses writers
in the action itself. Experimental `--semantic` also follows statically
resolved calls with argument bindings. Both collect same-slot attribute
guards and assume the direct object slot remains stable. Opaque routines
supply no rules. The VM executes proposed commands. The planner reads
neither replay evidence nor oracle solutions. See [planning studies](planning.md)
for paired evaluation.

## Temporal search

```sh
z=target/release/invisisolver
"$z" target/planetfall.z3 room=Courtyard 31 1 --graph --temporal --explore --frotz --states=1000 --facts=target/time.jsonl
jq -c 'select(.forecast)' target/time.jsonl
"$z" target/planetfall.z3 --ir --routine=7b24 | jq '.event_rules'
```

The experimental policy starts with semantic regression. In single-player
stories it can infer an opening bit from a single unambiguous open writer
when there are no close writers. It uses the current room global when the
player starts inside another object.

If ordinary proposals fail, the planner tries a separate graph pass. It
advances one wait at a time until an exit becomes traversable, a goal
object moves, a requested attribute changes, a containment goal suggests
an action, or a callback suggests a prerequisite. While the actor is nested,
an object arriving in the room can also restart ordinary proposals.
Each command consumes depth and goes through ordinary VM execution and
work accounting. The pass can use grammar-derived boarding and leaving
forms beyond the reduced exploration vocabulary. It prefers one syntax
per handler and a noun from the current scope.

Static `event_rules` link a unit counter update to an equality comparison
through its unique reaching memory definition. The comparison and a literal
containment test must guard a move, attribute change or random draw. During
search, a `forecast` record identifies the newly reached node and the
candidate effects. The VM must have observed the indirect call, the update at
the expected PC and the corresponding change in the global. The counter
must be able to reach the trigger within the remaining turns at one step
per turn, using wrapping 16-bit arithmetic.

The pass tries to establish or preserve positive containment conditions for
world changes. It also tries to avoid a random draw guarded by being outside
a container. This is a search preference. A random branch can be beneficial,
a callback can stop running, and other prerequisites may still fail. The VM
checks each transition. The ordinary broader search passes remain available
when this pass exhausts its proposals within budget. The model does not cover
arbitrary timers, multiple coordinated actors or all possible schedules.

See [ZIL source audits](zil.md) for fixture-based checks of state changes and guards.

See the [object and transition inventory](model.md) for field domains, guarded writes and dispatch recovery.

## Command paths

Use `--ir --handlers --paths` to export functions, opaque routines and object names for [command composition](composition.md). This view skips summary analysis and retains computed variable loads and stores. The concrete evaluator supports selectors for globals only.

Use `--ir --trace=FILE --trace-only --prompt-bytes` to record private prompt state. Apply each turn's byte pairs in order, starting with the story image and boot record. Each record includes the generator's initial seed, state, period and index. Use the preceding record for a command prediction. These records contain story data.

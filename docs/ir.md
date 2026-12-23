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

Experimental `--graph --semantic` and `--strong --semantic` use the lifted
attribute writers for subgoal regression. The planner follows statically
resolved calls with argument bindings and collects same-slot attribute guards.
It assumes the direct object slot is stable across the relevant tests and writes.
It falls back to direct opcode scanning for unavailable handlers. These rules
guide search and the VM executes commands. The planner does not read traces
or oracle solutions. It does not yet generate waiting plans from timer candidates.
Use `subgoals semantic --protect-work` with a Stoneburner planning suite.

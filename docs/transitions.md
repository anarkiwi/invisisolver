# Transition extraction and replay audit

Use a version 3 story and its recovered dezorkify IR. Both commands check the story hash.

```sh
cargo run --release --bin transitions -- STORY ir.json > graph.json
cargo run --release --bin transitions -- STORY ir.json --seed 1 \
  --replay first.txt --replay second.txt > report.json
```

Graph construction takes no commands. Each root binds a dispatch stage and an action or receiver to a context. Follow the root context ID into `summaries` for the transitive sets of predicates, possible writes and open call sites. Use the original `contexts` to keep alternatives and their site guards separate. Queue registrations also have summaries. The `edges` index adds candidate targets from calls through properties, exit records, dispatch tables and timer queues. Mutable fields can invalidate these candidates.

For a write PC, `writes` identifies the regions and `writers` maps each region back to potential producers. Region IDs index `regions`. The instruction in `nodes` contains symbolic effects, operand origins and control flow. Guard conditions use predicate truth. The encoded branch sense determines whether the machine jumps. Expressions can have multiple incoming definitions. A summary includes alternatives from different paths and cannot establish that every effect can occur in the same invocation.

Each replay uses a fresh machine and a file with one input line per command. The observer starts at boot. The report records boot discrepancies separately. Per-input checks use live pre-instruction operands and evaluate the IR against the current frame, globals and object tree. Guard history is scoped to a call frame. Calls are checked for both membership in the candidate set and the target computed from the packed operand. Writes are compared by changed byte within an instruction, with the last value retained for repeated writes. The model includes V3 line and parse buffers for ASCII commands with constant or global buffer addresses and initial dictionary entries.

Inspect `reports[].turns[].gaps` for differences by PC. A passing audit checks only executed paths. The VM supplies intermediate states and random values. The audit does not prove reachability, parser completeness, RNG prediction or an independent prompt-to-prompt simulation.

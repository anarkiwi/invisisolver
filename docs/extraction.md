# State machine extraction

Run `./prepare.sh`, `tests/fixtures.sh` and `cargo build --release --locked` first.

```sh
solver=target/release/invisisolver
$solver target/zork1.z3 --analyze > target/zork.json
$solver target/suspended.z3 --analyze 'poet,w' 'poet,west' > target/poet.json
$solver target/zork1.z3 room=Kitchen 4 1 --graph --compact --explore
$solver target/suspended.z3 in=tres:Poet 3 1 --strong --compact --actors
$solver target/timed.z3 VICTORY 6 123456 --strong --compact --facts=target/machine.jsonl
```

## Grammar and dispatch

The decoder reads seven-byte V3 ZIL vocabulary records and checks the linked VERBS, ACTIONS and PREACTIONS tables. It derives the dispatch slot count from the pointer table, validates unbound slots and emits only verbs with dictionary names. Fixed records use eight bytes with an optional zero pad after each list. Compact records use two, four or seven bytes according to arity and encode prepositions in six bits. It also recognizes ZILF lists after PREACTIONS. A spelling is chosen by length and then dictionary order. The report retains aliases, normalized eight-byte syntax rows and each template under its action ID and arity. Routine addresses are byte offsets. The preaction address can be zero.

| Fixture | Dictionary entries | Verb codes | Syntax rows | Action and arity pairs | Action slots |
|---|---:|---:|---:|---:|---:|
| Zork I | 684 | 135 | 267 | 175 | 148 |
| Suspended | 676 | 104 | 236 | 151 | 119 |
| Planetfall | 668 | 104 | 252 | 161 | 138 |
| Zork II | 689 | 135 | 269 | 175 | 148 |
| Zork III | 600 | 135 | 267 | 175 | 148 |
| Suspect (r14) | 674 | 115 | 263 | 176 | 145 |
| Mini-Zork I (r34) | 536 | 101 | 212 | 129 | 106 |
| Mini-Zork II (r2) | 501 | 96 | 198 | 127 | 104 |

These counts precede object and actor binding. Suspended has one row for action 71 with unresolved preposition 238. Its template is null. The other row for that action has a known preposition. The ZIL generator skips unresolved templates. The generator infers noun lists from vocabulary pointers and room-local objects from door references. Use `--actors` for Suspended.

With no command arguments the analyzer probes zero-object templates and directions. Explicit commands replace these defaults. By default workers run each command separately at the first prompt with seed 1. See [object outcomes](objects.md) for prefix replay and comparisons across seeds. A call to an ACTIONS routine is evidence of reaching that handler. A command can invoke multiple handlers or be intercepted before reaching one.

Under `observed` the report includes

* Per-command dispatch call sites, input byte addresses, changed address/value pairs, global updates and random draws.
* The intersection of addresses read before a write and addresses written, aggregated across probes. This identifies candidate persistent dependencies and can include parser workspace.
* Global increment and decrement events as arrays of instruction PC, zero-based global index, signed step and optional signed comparison operand. Checked increments test greater than and checked decrements test less than after a wrapping 16-bit update.
* RANDOM instruction PC and observed range pairs. A single site can have multiple ranges.

These are observations of executed code. An update does not imply that its global is a timer or follows the same recurrence on another path.

## Compact graph

The two reductions act at different stages.

1. During expansion, keep VM control state and the dynamic inputs read before overwrite. Host commands and containment also depend on room, object links, flags and properties. Include those bytes even if the VM never reads them. Treasure search keeps full memory. For every join, mark any differing bytes between the two snapshots. Newly discovered inputs that distinguish a prior join trigger a fresh pass. Otherwise the solver expands the key and reindexes representatives in place.
2. During planning, partition the bounded graph by strong bisimulation. Success, loss and cutoff have separate classes. Two prompts can share a class only if the same command labels lead to the same sets of successor classes. When a class splits, reconsider predecessors of moved members. Inside each final class keep one textual witness per distinct successor set. Solve the resulting graph and use the live prompt to look up its class on each turn.

This preserves the bounded win and worst-case cost under the generated commands. It deliberately ignores differences in prose unrelated to the goal and the probability of outcomes. A command that differs only beyond the search horizon can share a witness within this model. The solver still executes the parser and enumerates individual random results during discovery. Only the first reduction saves VM executions.

With `--facts`, [execution rows](graph.md) include call site/routine pairs and global updates. A `refined_live` row updates the pass projection. In a successful compact pass, `classes` maps concrete node numbers to class IDs. Each `class` row gives a command `witness` and its `successors`. Policy rows use class IDs. Follow the class map when comparing raw outcomes with policy choices.

## Bounded checks

Counts include synthetic executions and discarded passes. Both examples above replay through the VM.

| Goal | Baseline executions | Compact executions | Final prompt states → classes | Final command edges → witnesses |
|---|---:|---:|---:|---:|
| Kitchen, seeded | 127,434 | 70,585 | 2,739 → 30 | 70,552 → 82 |
| Poet holds tres, strong | 602,569 | 119,788 | 884 → 167 | 82,091 → 643 |

The depth cutoff contributes to the small final class counts. These are local models for specific goals and command generators. Extending the horizon requires rebuilding them.

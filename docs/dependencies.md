# Comparing inferred dependencies with a hand solution

Use [matching ZIL recovery data](zil.md#experimental-planner) for the exact release in the [oracle](oracle.md). The extraction step sees the story and its IR only. The separate comparison step receives the hand solution. Neither step runs a walkthrough. Keep graphs and reports private with the recovered data.

```sh
set -eu
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --derive target/zork1.json >target/graph.json
"$solver" target/zork1.z3 --compare tests/oracles/zork1.json target/graph.json >target/diff.json
jq '{counts, matched, extra, location_only}' target/diff.json
jq '.nodes["open-dam"]' target/diff.json
```

To find a rule supporting one pair, look up its zero-based rule index.

```sh
jq --slurpfile graph target/graph.json '
  .witnesses[] | select(.[0]=="enable-dam" and .[1]=="open-dam")
  | $graph[0].rules[.[2]]' target/diff.json
```

## What the graph represents

The version 1 graph has a story digest and a list of rules. A rule links guard atoms in `requires` to possible writes in `effects`. Literal writes include the routine and instruction addresses in decimal. The graph uses object numbers and zero-based globals. A detached object has the effect `out=#N`. A command names a candidate phrase recovered from syntax or an exit. Some rules have no grounded command.

If the IR has no selected dispatcher, the graph reports a null `dispatcher` and retains literal writes and V3 exits. Planning still requires a selected dispatcher.

The extractor reads dominating tests, including signed comparisons, zero tests, attribute checks and direct containment. It omits tests on dispatch roles from the persistent global requirements. It also omits globals whose reaching definition is a computed temporary. A write with an unresolved argument can contribute to `unresolved_writes` even when a command rule covers a particular binding.

V3 recovery also uses the opening state at seed 1. It binds actors and objects and reads item access through enclosing containers. Actor exits retain the actor ID and exclude intercepted routes. Pickup rules use the opening location, which may change during play. A `transfer` rule records eligible item IDs for an actor and the opening condition for each destination. This represents the combinations compactly. The comparator instantiates the pairs appearing in the oracle. Only a VM replay can establish whether a specific transfer works, including the effects of capacity, location and intervening actions.

### Computed moves

For a move with nonliteral operands the extractor follows reaching constants, equality guards and forwarded local arguments back through calls with one target. Each candidate records the write site and a `calls` array of caller routine and call PC pairs in execution order. In V3 a room handler can also supply the current room. The extractor keeps guards from the calls and the write. Detaching an object establishes its absence from every container. Moving it to another direct parent may still leave it inside the original container.

`unresolved_writes` counts the original nonliteral sites even if some bindings succeed. Where available, `origin_paths` keeps the moved object, destination and guards together on each incoming path. Without that evidence the extractor skips pairs of ambiguous operands and follows only one witness per repeated call edge and binding.

### Contributions to a total

The graph's `sums` array describes a global computed by adding a base global to a helper's return value. The helper must accumulate a property over a child and sibling traversal and return the accumulator. The graph records zero-based `slot` and `base`, the container and property numbers, and the calculation sites.

The [interaction planner](interactions.md#planning-from-a-winning-total) consumes these sums directly from the IR. It can propose transfers using a numeric win condition alone.

The report's `contributions` links direct deposits to milestones testing the resulting global. Each row identifies the source and target milestones, the item, its initial signed property value and a zero-based index into `sums`. Properties can change and a contribution alone cannot establish the requested total. Contributions remain separate from direct matches. Check simultaneous containment and the base value on replay before adding them up.

```sh
jq '.contributions[] | select(.to=="complete-case")' target/diff.json
```

## Reading the report

A direct candidate edge needs one rule with a prerequisite implied by a source milestone literal and an effect implying a destination literal. For example, an exact write of 1 supplies a nonzero guard. Direct containment can satisfy an ancestor test. A shared room from a compound source milestone is listed separately in `location_only` when it is the sole evidence.

- `matched` and `missing` cover required direct prerequisite pairs. `required_ids` includes prerequisites common to all ways of satisfying `require`. `alternatives` separates optional dependencies, including edges into optional branches. `strategy.declared` lists nonbinding preferences and `strategy.observed` lists those with candidate evidence. `extra` lists candidate pairs outside the oracle's transitive order and declared preferences. Investigate these as possible alternative routes or modeling errors.
- `witnesses` identifies one supporting rule for each candidate pair. `nodes` separates matched, missing and unsupported literals. A milestone contributes to `nodes_with_effects` with even one matched literal. A conjunction may still have missing terms. `unmatched` lists graph atoms without a milestone match.
- This is a structural comparison. It does not check first occurrence, strictness, budgets, safety, the final victory predicate or whether alternative branches can coexist. Use `--oracle` on the actual route for those checks.

## Planner regressions

The experimental planner can follow V3 exit routines that return a literal destination from the recovered return set. It regresses through global and attribute guards and looks up matching literal writes in direct-object handlers. Two-object syntax can add a tool possession requirement. A writer's scope uses its opening room or holder. The preferred pass tries one ready writer per identical guard list for a requested fact. A retry can include the other commands with the remaining budget.

```sh
"$solver" target/zork1.z3 --plan target/zork1.json room=Cellar 12 1 100
"$solver" target/zork1.z3 --plan target/zork1.json goals=tests/goals/equipment.json 12 1 100
```

These tests supply a target state only. They exercise distinct parts of the hand solution. Use [milestone search](zil.md#milestone-search) to test sequencing with the objectives supplied. A matching write can belong to a callback or helper with no known command. Inspect the rule’s `command` and `requires` before treating a match as executable.

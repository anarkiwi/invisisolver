# Discovering object interactions

Use [dezorkify IR 1.5](zil.md#experimental-planner) and a matching V3 story. Keep the IR, index and search reports private.

## Which commands can change an object?

```sh
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --interactions target/zork1.json 'brass lantern' > target/lantern.json
jq '.forms as $forms | .patterns[] | select(.change.flag) |
    {form:$forms[.syntax|tostring], conditions, change, pc}' target/lantern.json
"$solver" target/suspended.z3 --interactions target/suspended.json > target/interactions.json
jq .summary target/interactions.json
```

Omit the object to enumerate the story. Supply a unique name or a quoted `'#ID'` to restrict the subject of the write. A command can change something other than the named noun. A form identifies an original syntax row with its action number, verb aliases, slots and prepositions. A pattern joins a form to a potential write at an instruction address (`pc`). Each pattern has a conjunction of recovered conditions. Multiple patterns for a write represent alternatives.

| Field | Meaning |
| --- | --- |
| `flag` | Object, attribute bit and required or new Boolean value |
| `parent` | Object and holder, with a required truth value for a condition. Holder zero means detached. |
| `equal` | First argument, list of alternatives and whether one must match |
| `global` | Zero-based global slot, list of possible words and whether one must match |

The roles `actor`, `room`, `direct`, `indirect` and `action` refer to a possible parser binding. A `fixed` value is a literal. The `writers` map retains IR region IDs and direct writers of attributes, parent links, properties and globals tested by the patterns. Add 16 to a global slot to look up its raw variable. A null object or bit in a region can alias any corresponding value. Match writer PCs to patterns in the full index to find potential commands that set a prerequisite. Some writers have no recovered command.

The story-wide `summary` counts distinct writer instructions for attributes and parent links, syntax alternatives and recovered links. It stays the same for a filtered query. The compiler starts from command and receiver roots with possible object writes, follows call contexts and substitutes known operands and unambiguous argument origins. It uses supported equality, zero, attribute and containment tests. Missing conditions, earlier handlers, computed targets, redispatch and timers can change an outcome. Property and global writes alone do not generate commands. Treat the index as hypotheses. Absence of a pattern cannot prove that an object is immutable.

## Testing predictions in search

Prepare the [ending-only oracle](campaign.md#removing-guidance) for the selected story. A failed victory check exits with status 1 and still produces a report.

```sh
game=zork1
"$solver" "target/$game.z3" --interact "target/$game.json" "target/$game-end.json" 600 1 10000 > "target/$game-search.json"
jq '.search.interactions' "target/$game-search.json"
```

This experimental mode extends [first-pass exploration](navigation.md#experimental-exploration). It prioritizes existing first attempts and local moves, then tries additional interactions. At each prompt it enumerates actors, their inventories, nearby objects and contents behind passable container gates. It binds up to two nouns, checks supported conditions and skips effects that already hold. One spelling is tried per candidate. A repeated actor, action, object pair, room, pair of current parents and writer PC can be skipped even if some other state has changed. This limits work and can miss routes. A novelty stop means the policy has no more first attempts.

* `predictions` counts offered and executed interaction probes, exact parser matches (`bound`) and probes with at least one confirmed prediction (`verified`). Confirmation needs the matching actor, action and objects, the predicted resulting value and the predicted instruction as the last writer changing that parent byte or attribute bit. The list `verified_writers` deduplicates those PCs.
* `observed` covers every executed turn, including movement, background activity and failed branches. It classifies net object changes by matching writer PC and field. A concrete match fixes the target and bit where applicable. A dynamic match permits unknown components. A missing match lacks consistent writer evidence. Counter writes count changed global words at recovered setter PCs, including bookkeeping.
* These counts describe exploration across branches. The final `verdict` comes from replay of the selected inputs only.

## Planning from a winning total

If a winning predicate compares a global to a target with `=`, `>=` or `>`, `--interact` checks whether [the recovered data flow](dependencies.md) computes that global by adding a base global to a sum over the direct children of a container. This uses the same calculation as `--derive`. The planner scans object property tables for the summed field. It gives the transfer planner each possible object and destination pair without changing the win predicate or adding any required milestones.

At each prompt where the ending can be pursued, the planner checks the current total, property values and parents. It requests routes for positive contributors with a holder outside the destination. A route can start by moving an actor, opening an intervening container, picking up a contributor or putting it away. The VM executes one step before the planner checks the live state again. The queue favors higher deposited totals, objects already carried by an actor, shorter routes and higher values, in that order.

The search can reuse the same step for the same object, holder, room and destination when the deposited amount improves or a different set of portable safeguards is active. Other changes can still require a retry that this policy skips. The planner cannot assume all positive objects can coexist, all properties are constant or every insertion immediately triggers recomputation. It keeps ordinary exploration available.

```sh
jq '.search.aggregates[] | {sum, contributors, items, base, deposited, value, consistent}' target/zork1-search.json
```

The report describes the state selected for replay. Each `sum` identifies the output and base global slots, helper, instruction, property and container. The contributor count includes all positive objects, even inaccessible ones. The `items` map records positive direct children and their individual values. The signed `deposited` total also accounts for negative children. The `consistent` check compares the observed global to the sum plus the observed base with VM word arithmetic. A consistent result does not prove a maximum or a win.

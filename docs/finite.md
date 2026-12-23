# Finite domains before play

Use the release build and [study environment](stoneburner.md). Compilation takes only the story and solver. Optional evaluation inputs select a terminal instruction and joint goal from the [assisted panel](ir-panel.md). They do not influence extraction. Keep reports private.

```sh
set -e
umask 077
python -m tools.finite target/planetfall.z3 --terminal-pc 78302 \
    --goal '{"global:55":1,"global:59":1,"global:117":1}' >target/finite-planetfall.json
python -m tools.finite target/zork1.z3 --terminal-pc 43093 \
    --goal '{"global:107":1}' >target/finite-zork1.json
python -m tools.finite target/suspended.z3 --terminal-pc 54670 --operation call \
    --goal '{"global:150":1,"global:151":1}' >target/finite-suspended.json
jq '.stats,.plan' target/finite-planetfall.json
jq '. as $m | .plan.rules[] | $m.rules[.]' target/finite-planetfall.json
```

## Projection and search

The compiler starts with [story fields](model.md) before boot. It retains compact global word-flow domains in `words`. The separate `domains` map contains values derived by closing the emitted assignments. These two analyses answer different questions.

* Each prefix ends at a write. Walk its dominator chain in execution order, keeping the last resolved assignment per field. Carry positive and negative membership predicates together. Bind action and object slots using the grammar dispatcher. Record skipped tests, calls and writes in `gaps`. Unresolved final assignments have no prefix rule.
* Ground unary grammar effects over dictionary nouns, reusing each binding in all its tests. Infer actor candidates from literal actor stores and GET recipients. Add decoded exits with source room and direction constraints. A door requiring an additional check is marked as a gap.
* A worklist propagates new values to waiting rules. All conditions on one variable must hold for the same value. Different variables may have obtained their values on incompatible paths. `enabled` lists rules that pass this relaxed test.
* Regression starts with the entire goal. A producer must preserve every other required fact or establish a compatible replacement. Intersect all requirements on each field, deduplicate equivalent subgoals and search in increasing prefix count. `--limit` bounds expanded subgoals. An exhausted queue, an out-of-domain goal and a work limit give separate results.
* `victory` links [terminal dependencies](victory-slice.md) to emitted rules by routine and instruction. A site can have many groundings. The supplied goal is a separate query.

A witness is a sequence of abstract assignments. Empty gaps do not establish command applicability. The projection omits alternatives at joins, unresolved selector aliases, helper effects, general arithmetic, scheduling, scope, boot changes and later overwrites. Intermediate tests can be applied to entry values. Consequently it can both miss feasible paths and admit impossible ones. No negative result proves the game unsolvable.

## Three-game development comparison

Freeze the [paired fidelity reports](fidelity.md) and use the matching panel exports. Only this separate scoring step reads solutions. It boots the VM once per seed and reconstructs subsequent prompt fields from the saved mainline deltas.

```sh
for game in planetfall zork1 suspended; do
    python -m tools.finite_audit target/$game.z3 target/finite-$game.json \
        target/fidelity-$game.json target/quality-panel/$game/recover.rules >target/fa-$game.json
    jq '.hand,.seeds[].counts' target/fa-$game.json
done
```

| Story | Fields | Prefixes / write sites | Rules after grounding | Enabled | Varying fields | Terminal dependency sites |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Planetfall | 10,392 | 520/971 | 2,947 | 1,443 | 343 | 491 |
| Zork I | 10,138 | 318/723 | 2,667 | 658 | 221 | 1 |
| Suspended | 8,074 | 233/565 | 3,684 | 1,227 | 458 | 285 |

Hand effects count parent and attribute assignments per exported operator, including arrivals. Coverage requires a producer anywhere. Enabled coverage additionally requires a producer in the relaxed closure. Joint coverage requires one rule containing all the operator's effects, allowing extras. These metrics omit wording, ordering, duration and goal evidence.

| Story | Hand effects covered | Enabled coverage | Joint coverage of nonempty operators |
| --- | ---: | ---: | ---: |
| Planetfall | 291/366 | 135/366 | 195/257 |
| Zork I | 382/592 | 140/592 | 236/385 |
| Suspended | 20/100 | 18/100 | 6/65 |

For each paired prompt, use frozen lexical alternatives and the actual preceding state. Union matching effects across rules with grammar actions or positive command bindings. Negative exclusions alone cannot identify a command. Count exact sets on changed turns. Extra facts include false predictions on unchanged turns. Suspended counts are per seed for 1, 2, 3 and 42. The other stories use seed 1.

| Story | Main exact | Main extra facts | Alternate exact | Alternate extra facts |
| --- | ---: | ---: | ---: | ---: |
| Planetfall | 71/260 | 244 | 11/72 | 247 |
| Zork I | 76/390 | 68 | 8/248 | 66 |
| Suspended | 0/56 | 2 | 0/43 | 2 |

Planetfall reaches the three repair flags in seven abstract steps. Two steps include gaps. The course-control prefix requires a clear socket and an open, intact cube, and installs the replacement while setting the flag. The projection permits removing the fused part before opening the cube. This exposes a missing applicability constraint.

Zork I stops before regression. The score update adds a helper argument at PC 39025. The assignment projection leaves the score at zero, so the 350-point predicate cannot enable the unlock. The terminal slice stops at a room callback argument.

Suspended reaches the two reset flags in six abstract steps. Every step has gaps, including the code comparisons. Neither witness supplies a complete command schedule to the [native planner](regression.md). No autonomous win was verified. The [concrete composition audit](composition.md) provides a reference for recovering missing call context.

## Relation semantics

`tools.finite_plan.Relation` serves the static audit, regression, closure and [complete command paths](composition.md#shared-transition-queries). Each variable has a conjunctive membership or exclusion test. Repeated tests intersect. Grammar action alternatives constrain the same parameter as handler tests. All assignments occur simultaneously and unspecified fields persist.

* `forward(state, params)` returns the sparse writes on success. A missing input fails even a negative predicate. Omitted parameters are existential.
* `preimage(goals, domains, params)` rejects conflicting writes, retains unwritten goals and intersects the result with the guards. An empty conjunction admits the whole supplied input domain. A return value of `None` admits no predecessor.
* `closure(initial, rules)` applies those same normalized tests as values become available. The result is a per-field relaxation. A joint goal still needs regression because closure can combine values from different histories.

### Where information is lost

| Boundary | Retained | Lost or assumed |
| --- | --- | --- |
| SSA to static prefixes | Dominating guards and resolved assignments | Computed updates, helper context, path alternatives, aliases and later writes |
| Grammar to grounded effects | Unary binding and source room tests | Full parser scope, arbitrary actor selection, multi-object joins and scheduled dispatch |
| SSA to completed command relations | Correlated calls, random state, linked lists, table aliases and final byte writes | Unexamined input domains, parser behavior before dispatch and unsupported paths |
| Projection onto named object deltas | Parent and flag changes | Other persistent state and idempotent writes |
| Relations to factored closure | Possible values per field | Correlations across fields and histories |

The static compiler still emits approximations. Normalizing a prefix cannot reconstruct an omitted helper call. Physical command relations can enter the same search directly. Keep physical addresses separate from named field keys. The bounded [Z3 routine queries](relations.md) and native whole-VM replay retain their own execution semantics. The finite checks do not establish equivalence with those engines.

### Hand operator preconditions

`joint_enabled` requires a single producer of all recorded effects, a predecessor in the inferred domains consistent with the hand operator's entry values and locations, and a successful forward check. It allows extra effects and existential command parameters. Delayed arrivals can describe a different instant from the first change. This is a test of representability as one assignment. `outside_location` counts single-producer candidates with at least one absent location. The audit repeats both measurements with closure initialized at the first input prompt in `seeds[].boot_hand`. No player command is executed for this comparison.

| Story | Single producer | Outside location before / after boot | Jointly enabled before / after boot |
| --- | ---: | ---: | ---: |
| Planetfall | 195 | 191 / 191 | 3 / 3 |
| Zork I | 236 | 236 / 185 | 0 / 46 |
| Suspended per seed | 6 | 6 / 6 | 0 / 0 |

Initialization accounts for some missing Zork I locations. Planetfall and Suspended still lack the movement and actor transitions required to reach most hand entry states. The discrepancy arises before the planner orders the subgoals.

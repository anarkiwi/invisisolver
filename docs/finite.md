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

* Ordinary prefixes end at a write. Walk its dominator chain in execution order, keeping the last resolved assignment per field. Carry positive and negative membership predicates together. Bind action and object slots using the grammar dispatcher. Record skipped tests, calls and writes in `gaps`. Unresolved final assignments have no prefix rule.
* For a loop-free routine that updates and tests a counter, enumerate returning paths. Capture operands at their SSA read sites. Compose literal additions and subtractions modulo 65,536 and pull subsequent comparisons back to entry values. Inline one level of direct zero-argument helpers that test and write the counter. Emit the last assignments together and retain their contributing instruction sites. Path counts can grow exponentially.
* For counter initializers in ordinary prefixes, split a positive literal random draw plus a constant offset into possible assignments. Keep the draw in `gaps`. Search can select an outcome without proving the random generator will produce it.
* Ground unary grammar effects over dictionary nouns, reusing each binding in all its tests. Infer actor candidates from object-bounded stores, forwarded literal arguments, initial entries of bounded table reads and fixed GET recipients. Unknown word domains cannot identify actors.
* Bind each exit to a source room, direction and actor. For a routine exit, keep each nonzero literal object return with its branch conditions and resolved dominating writes. Incompatible direction tests eliminate alternatives. An adjacent actor move and store of the same destination argument identify a room global when unique. For a door, infer the unique attribute that the OPEN handler sets on its direct object after checking the bit is clear. Require that attribute on the door object. An ambiguous bit or unknown door leaves the property in `gaps`. See the [timed door check](passes.md#timed-door-check) for independent replay.
* Reuse the actor move and room store pair for direct calls. When both instructions are in the helper entry block and the actor is fixed, bind the actual literal destination once. Keep the caller predicates, both write sites and the call site. The call remains in `gaps` because the rest of the helper is unresolved.
* Recognize a decimal parser by a loop carrying `acc * 10 + (byte - 48)`, a global store of the accumulator and a shared dictionary address stored and returned. A unique match exposes the global as the `number` parameter. `tools.bindings.parse_number(index, command, report["number_token"])` binds a single unsigned decimal word through the dictionary. Parser-specific range checks and scope still require replay.
* A worklist propagates new values to waiting rules. All conditions on one variable must hold for the same value. Different variables may have obtained their values on incompatible paths. `enabled` lists rules that pass this relaxed test.
* Regression starts with the entire goal. A producer must preserve every other required fact or establish a compatible replacement. Intersect all requirements on each field, deduplicate equivalent subgoals and search in increasing prefix count. `--limit` bounds expanded subgoals. An exhausted queue, an out-of-domain goal and a work limit give separate results.
* `victory` links [terminal dependencies](victory-slice.md) to emitted rules by routine and instruction. A site can have many groundings. The supplied goal is a separate query.

A witness is a sequence of abstract assignments. Empty gaps do not establish command applicability. Ordinary prefixes can lose alternatives at joins, evaluate intermediate tests on entry values and miss later overwrites. Both projections can omit selector aliases, helper effects, general arithmetic, scheduling, scope and boot changes. Consequently it can both miss feasible paths and admit impossible ones. No negative result proves the game unsolvable.

## Three-game development comparison

Freeze the [paired fidelity reports](fidelity.md) and use the matching panel exports. Only this separate scoring step reads solutions. It boots the VM once per seed and reconstructs subsequent prompt fields from the saved mainline deltas.

```sh
for game in planetfall zork1 suspended; do
    python -m tools.finite_audit target/$game.z3 target/finite-$game.json \
        target/fidelity-$game.json target/quality-panel/$game/recover.rules >target/fa-$game.json
    jq '.hand,.seeds[].boot_hand.location,.seeds[].counts' target/fa-$game.json
done
```

| Story | Fields | Static alternatives / write sites | Rules after grounding | Enabled | Varying fields | Terminal dependency sites |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Planetfall | 10,392 | 1,098/971 | 3,593 | 2,043 | 378 | 491 |
| Zork I | 10,138 | 424/723 | 2,792 | 734 | 229 | 1 |
| Suspended | 8,074 | 2,940/565 | 10,565 | 5,895 | 474 | 285 |

Hand effects count parent and attribute assignments per exported operator, including arrivals. Coverage requires a producer anywhere. Enabled coverage additionally requires a producer in the relaxed closure. Joint coverage requires one rule containing all the operator's effects, allowing extras. These metrics omit wording, ordering, duration and goal evidence.

| Story | Hand effects covered | Enabled coverage | Joint coverage of nonempty operators |
| --- | ---: | ---: | ---: |
| Planetfall | 292/366 | 289/366 | 195/257 |
| Zork I | 382/592 | 141/592 | 236/385 |
| Suspended | 88/100 | 86/100 | 30/65 |

For each paired prompt, use frozen lexical alternatives and the actual preceding state. Union matching effects across rules with grammar actions or positive command bindings. Negative exclusions alone cannot identify a command. Count exact sets on changed turns. Extra facts include false predictions on unchanged turns. Suspended counts are per seed for 1, 2, 3 and 42. The other stories use seed 1.

| Story | Main exact | Main extra facts | Alternate exact | Alternate extra facts |
| --- | ---: | ---: | ---: | ---: |
| Planetfall | 72/260 | 244 | 13/72 | 247 |
| Zork I | 77/390 | 68 | 8/248 | 66 |
| Suspended | 2/56 | 4 | 0/43 | 4 |

Planetfall reaches the three repair flags in nine abstract steps after 384 expansions. Four steps include gaps. The seven-step witness at `3ac494f` treated a zero test after a decrement as an entry test. The corrected final branch requires global 187 to start at one. The witness initializes it to two at PC 72900 and decrements it twice, matching the seed 1 replay. Three is also a possible initial draw. The course-control prefix requires a clear socket and an open, intact cube, and installs the replacement while setting the flag. The projection permits removing the fused part before opening the cube. This exposes a missing applicability constraint.

Zork I stops before regression. The score update adds a helper argument at PC 39025. The assignment projection leaves the score at zero, so the 350-point predicate cannot enable the unlock. The terminal slice stops at a room callback argument.

Suspended reaches the two reset flags in six abstract steps. Every step has gaps, including the code comparisons. Neither witness supplies a complete command schedule to the [native planner](regression.md). No autonomous win was verified. The [concrete composition audit](composition.md) provides a reference for recovering missing call context.

## Relation semantics

`tools.finite_plan.Relation` serves the static audit, regression, closure and [complete command paths](composition.md#shared-transition-queries). Each variable has a conjunctive membership or exclusion test. Repeated tests intersect. Grammar action alternatives constrain the same parameter as handler tests. A signed comparison can include a wrapping offset. Constant `effects` and self-additions in `deltas` have disjoint targets and take effect simultaneously. Unspecified fields persist. Regression subtracts each delta from the allowed output values. Search packs domains with arithmetic producers into 65,536-bit sets and rotates them for inverse updates. Other fields retain ordinary sets, including properties wider than a word. Closure uses word masks to propagate reachable values through enabled translations until stable.

* `forward(state, params)` returns the sparse writes on success. A missing input fails even a negative predicate. Omitted parameters are existential.
* `preimage(goals, domains, params)` rejects conflicting writes, retains unwritten goals and intersects the result with the guards. An empty conjunction admits the whole supplied input domain. A return value of `None` admits no predecessor.
* `closure(initial, rules)` applies those same normalized tests as values become available. The result is a per-field relaxation. A joint goal still needs regression because closure can combine values from different histories.

### Where information is lost

| Boundary | Retained | Lost or assumed |
| --- | --- | --- |
| SSA to static prefixes | Dominating guards, resolved assignments and ordered counter paths | General computed updates, indirect calls, aliases and later writes outside composed paths |
| Grammar to grounded effects | Unary binding and source room tests | Full parser scope, arbitrary actor selection, multi-object joins and scheduled dispatch |
| SSA to completed command relations | Correlated calls, random state, linked lists, table aliases and final byte writes | Unexamined input domains, parser behavior before dispatch and unsupported paths |
| Projection onto named object deltas | Parent and flag changes | Other persistent state and idempotent writes |
| Relations to factored closure | Possible values per field | Correlations across fields and histories |

The static compiler still emits approximations. Normalizing a prefix cannot reconstruct an omitted helper call. Physical command relations can enter the same search directly. Keep physical addresses separate from named field keys. The bounded [Z3 routine queries](relations.md) and native whole-VM replay retain their own execution semantics. The finite checks do not establish equivalence with those engines.

### Hand operator preconditions

`joint_enabled` requires a single producer of all recorded effects, a predecessor in the inferred domains consistent with the hand operator's entry values and locations, and a successful forward check. It allows extra effects and existential command parameters. Delayed arrivals can describe a different instant from the first change. This is a test of representability as one assignment. `outside_location` counts single-producer candidates with at least one absent location. The audit repeats both measurements with closure initialized at the first input prompt in `seeds[].boot_hand`. No player command is executed for this comparison.

| Story | Single producer | Outside location before / after boot | Jointly enabled before / after boot |
| --- | ---: | ---: | ---: |
| Planetfall | 195 | 0 / 0 | 184 / 184 |
| Zork I | 236 | 236 / 0 | 0 / 229 |
| Suspended per seed | 30 | 0 / 0 | 28 / 28 |

### Movement coverage

The audit counts distinct actor and location pairs required by all hand operators. The reference is `39ecae7` with the same stories, hand operators and seeds. The last two columns use the first input prompt to seed closure. A covered pair means that a parent value occurs somewhere in the relaxed domain. It gives no guarantee that the actor can reach it on schedule.

| Story | Story image | Reference after boot | Current after boot |
| --- | ---: | ---: | ---: |
| Planetfall | 65/65 | 61/65 | 65/65 |
| Zork I | 1/83 | 83/83 | 83/83 |
| Suspended | 25/25 | 25/25 | 25/25 |

Planetfall's pod exit returns room 96 on one branch. The compiler retains the hatch flag test and a write to global 133. A signed comparison at PC 29043 remains a gap. The crossing from room 179 to 236 tests global 3. Routine 35422 increments global 158 at PC 35516. Helper 35906 tests the intermediate value 24, resets the counter and can toggle global 3. The composed rule requires 23 at entry. Closure derives exactly 0 through 23 without seeding the intermediate value.

At turn 236 all eight predicted writes agree with the frozen prompt state, including the reset and toggle. Applying the callback directly to the preceding prompt agrees on its predicted writes for 23 of turns 213–236. At turn 224 global 118 changes during the command and the prediction for global 192 is 65 instead of 60. Prompt states do not generally identify callback inputs.

### Planetfall numeric movement

At PC 56390 the caller passes room 146 to routine 52378. This moves object 52 and updates global 0 from the same argument. The rule requires room 3, nonzero global 143, action 116, direct object 212 and numeric argument 384. The decimal parser writes global 171, so the numeric equality tests the command argument independently of the previous prompt.

On seed 1, starting immediately before turn 293 and carrying forward only the movement predictions, the commands `type 384`, `e`, `f`, `f` reproduce both the actor parent and room global through rooms 146, 82, 16 and 137. The frozen lexical alternatives omit the numeric command. This separate check leaves the paired prompt scores unchanged. The rule omits the visited flag.

Regression from room 3 with global 143 set finds the four moves in five expansions. Starting two turns earlier at the frozen prompt in room 105, regression finds six steps in ten expansions. These include entering room 3 and enabling the device. The first step uses a different direction binding with the same destination as the demonstration. Two steps have unresolved effects. The model also misses the device reset on turn 294.

From the story image, joint queries for the actor parent and room global at either 146 or 137 reach the 10,000-state limit. Full location coverage describes factored reachability. The route to the entry state remains unverified.

### Other stories

Zork I places the player during boot. Its cellar exit requires both global 126 and the open flag on object 240. Other conditional exits depend on handlers checking the current room, so the movement rule must update both the room and the actor's parent.

Suspended's actor lookup at PC 45276 reads a table with inferred indices 0 through 5. The resulting actors include all six individually addressed robots. The compiler also retains the literal group object 142 as a candidate. Location coverage does not measure the timing of concurrent travel or prove that every candidate accepts movement commands.

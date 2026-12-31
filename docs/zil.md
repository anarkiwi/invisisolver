# Planning from recovered ZIL

The experimental planner reads [dezorkify ZIL recovery data](https://github.com/anarkiwi/dezorkify/blob/a3fe0f63/docs/zil-ir.md). It links writes to candidate inputs, executes them in the original story and replays a solution from a fresh start. The player supplies a goal. The planner supplies the commands.

[Object interactions](interactions.md) use V3 IR 1.5 to list potential commands by affected object and test predictions during exploration.

For full games, [`--solve`](solve.md) combines recovered actions with a hand-authored domain and a victory oracle.

## Experimental planner

[Build the solver and prepare the fixtures](../README.md#build). Separately install dezorkify with `zil --ir` and its [matching MLIR plugin](https://github.com/anarkiwi/dezorkify/blob/a3fe0f63/docs/zil.md#mlir-setup). The runtime dependency pinned by Cargo provides the VM. Regenerate older sidecars with the CLI and plugin at the pinned revision. The solver requires IR 1.4 or later in the 1.x series.

```sh
umask 077
dezorkify zil target/zork1.z3 --ir target/zork1.json >target/zork1.zil
dezorkify zil target/suspended.z3 --ir target/suspended.json >target/suspended.zil
solver=target/release/invisisolver
"$solver" target/zork1.z3 --plan target/zork1.json room=Kitchen 4 1 100
"$solver" target/zork1.z3 --plan target/zork1.json goals=tests/goals/mailbox.json 3 1 100
"$solver" target/suspended.z3 --plan target/suspended.json global:190=3 1 1 100
"$solver" target/suspended.z3 --plan target/suspended.json goals=tests/goals/crew.json 20 1 20
"$solver" target/zork1.z3 --plan target/zork1.json 'in=lunch:small mailbox' 11 1 11
```

The last three arguments limit route length, select the seed and limit VM commands across all search phases. Replay is separate. Keep the JSON and ZIL private. The solver checks schema major 1, VM version and story SHA-256. It reads the JSON alone and uses original IDs throughout.

### What the adapter recovers

* V3 room goals use the status room global. Direct and attribute-gated exits supply possible directions and destinations. For a gate, the adapter follows the dispatcher's direct-object property into a handler and a single helper. It matches the object's argument with the local reaching the write and intersects positive action tests in caller and callee. A one-object syntax line supplies the verb.
* V3 attribute and inventory goals also use default handlers. The adapter recognizes direct attribute writes and moves from the direct object to the actor, including a move in a called helper. A conditional refusal on the parent's attribute can introduce a container prerequisite.
* For literal global writes in syntax handlers, the adapter walks incoming control flow to find actor and direct-object equalities, including alternatives before a join. It generates zero-object commands and addressed one-object commands with recovered prepositions. A returned success value alone never satisfies a global goal.
* A property vector of dictionary addresses supplies candidate nouns. The first matching prefix of a short-name word takes precedence. Commands can therefore contain accepted dictionary abbreviations such as `mailbo`. The VM resolves the actual object.

Recovery is partial. It needs a selected dispatcher. It can miss other vocabulary, computed targets, deeper calls and changes in scope. Candidate rules can omit guards, earlier interceptions and side effects.

### Following writes back to commands

For V3, `--plan`, `--scaffold`, `--execute` and `--causal` index the recovered `effect_paths` contexts for the requested facts. Each root must match the dispatcher stage, operand read and action or property receiver. Calls retain their context arguments, defaults and site guards. Within a routine, regression excludes sites reachable only through forbidden observations. Missing context data disables this inference. The planner starts at literal flag, property and global writes, attribute writes through routine arguments, moves to a known or symbolic parent, and removals of objects identified by the call context. It follows callers until it reaches a syntax handler or a direct or indirect object handler. It substitutes arguments from operand origins and carries branch conditions across calls. A property read feeding an indirect call can bind the receiver through its recovered routine field. Repeated visits with identical bindings and requirements share one result.

For a transfer at a control-flow join the adapter pairs each symbolic operand row with the guards for the same join and incoming edge. If a call obscures a symbolic value, the corresponding edge origin can still suggest a candidate for replay. A destination read from the status room must match a known room when exit data is available.

For a comparison of a unit increment or decrement against a literal, regression subtracts the adjustment to obtain the preceding value. The planner derives successive commands back to the initial counter value in the direction of the adjustment. Wraparound paths and resets during play may require other producers.

A room handler can read its own input. For a single dictionary word the adapter follows the first token through comparisons in the handler. It scopes the resulting commands to the room and the input instruction.

A comparison against a child or sibling in an inventory traversal can imply a prerequisite at routine entry. In Zork I the egg must be among the thief’s possessions for the release routine to open it. Regression asks how to put it there, then follows the recipient’s handler back to a two-object action. An applicable transfer takes precedence over ordinary insertion. The [fixture tests](../src/plan/ir/slice/tests.rs) exercise the same inference with different objects and a callback phase guard.

Set `INVISISOLVER_TRACE=1` to inspect the candidate rules. Each `slice` line on standard error gives a command, its prerequisites and the effect being pursued. Keep this output private with the IR.

The rules are hypotheses. Computed predicates, redispatch, changes to globals between calls, competing object handlers and scheduled execution can affect the outcome. The planner skips ambiguous receiver origins and does not schedule a callback merely because it found a matching routine. Fresh replay determines which milestones the commands actually reached.

### Actors, routes and containers

The V3 adapter finds actor candidates in literal comparisons with the dispatcher's actor variable. It retains original object IDs to distinguish actors with identical names. The opening actor can take unaddressed commands when the status global names a separate room. When an actor is aboard a vehicle, routing starts from the enclosing room and follows live parents again after each action. Containers shared with the actor require no opening for access from within. Addressed commands carry the actor's dictionary name.

The planner builds a directed graph from exits. Dijkstra's algorithm charges one command per edge and an extra command for a closed gate with an identified opener. A room callback can intercept an exit for one actor. The adapter recognizes an early return guarded by equalities on dispatch phase, actor, movement action and direction. For example, Suspended's Central Chamber intercepts Iris going northeast. Poet can take that exit.

For a goal such as `in=lunch:small mailbox`, the planner follows live parents to the owning actor or room, opens enclosing containers from the outside in, and uses a direct-object move to acquire the item. A move from direct to indirect object supplies candidate two-object commands and their prepositions. The planner reads the destination's location again after pickup. The [world fixture](../tests/world.inf) moves the receiving box to a different room during that command.

The [crew goal](../tests/goals/crew.json) describes one joint final state in Suspended. Waldo must have the crushed box in Central Chamber, Poet must have the cable, and Iris must be in Main Supply Room. The preferred search handles cargo before final positions and follows one route at a time. Each command runs on the VM before the next route calculation. The fallback can interleave candidates when sufficient command budget remains.

For two-object removal actions inferred from a target class and a held tool, the planner checks `here=OBJECT` and routes to the target’s current parent room at each prompt. A hidden actor can share the room and still reject the command. The VM checks the outcome.

Routing also considers global gates and guarded literal destinations returned by exit routines. For a recognized inventory limit on a passage, the planner can drop excess objects while retaining the cargo and required tool. For a guarded return it follows the recovered comparisons and attribute tests. Direct-object handlers can supply literal global writes, including ones requiring an indirect tool. See [dependency comparison](dependencies.md) for the graph format and planner checks. Scripted transport, capacity, general visibility, indirect exchanges between actors, and arbitrary room callbacks remain incomplete. A unary handler can reveal an item when a direct-object equality guards clearing a tested flag on it. Discovering a prerequisite involving several other objects still requires more reasoning. Standalone attribute writers use the opening location.

### Scheduled effects

In V3 the planner consumes [story-managed queues](https://github.com/anarkiwi/dezorkify/blob/a3fe0f63/docs/zil-ir.md#story-managed-queues) from `effect_paths.queues`. A missing queue disables this inference. At each prompt it evaluates supported zero tests and clock comparisons into the scanner, reads the current base and starting offset, and checks each record's enable flag, delay and packed callback. Record offsets and stride are bytes.

A callback context can lead to writes in helpers and to enabled registrations of other callbacks. A lookup by itself can identify an existing record. Scheduling a successor requires a nonzero enable write and no conflicting or unknown enable or delay writes. An inventory traversal can make possession of a particular object a prerequisite. For example, Zork I's thief can open the egg during a turn scan after acquiring it. Set `INVISISOLVER_TRACE=1` to inspect `queue` lines for potential effects. Replay determines which branches actually execute.

For a one-tick countdown, the planner can propose `wait` when its zero-object handler calls the scanner. Milestone search defers that choice when ordinary actions can pursue other goals and advance time. For a variable clock the planner prefers the argument-free handler with the largest positive literal store to the elapsed-time global at entry. If preferred planning fails, `--plan` retries with alternative writers under the same budget. A scanner can supply deadlines even if the adapter finds no command to advance time.

### Avoiding player death

`--plan` adds a required [never condition](goals.md#atoms) for the `death` banner. Search discards the command before accepting a goal or expanding a successor, even when the story offers another prompt. Fresh replay checks the same constraint. For other death messages or silent losses, supply required `never` conditions such as a death instruction address or a game-state test. An ending alone can also mean victory.

For V3, the planner locates inline prints of the banner and sites matching required `pc` or `text` exclusions, including alternatives in `any`. It looks for a branch with a desired write on one side and a forbidden site or a direct call to its routine on the other. A literal containment test or attribute test can then supply a protective prerequisite. The planner first tries commands that establish the safe condition, including moving an object into a container through its handler. A different writer may bypass that branch, so the fallback search can still try direct writers. Both passes prune observed deaths.

### Move budgets for fatal callbacks

At each prompt the planner matches enabled queue records to fatal branches by packed callback address, even when the callback never writes the requested goal. When the scanner compares the updated delay to a literal threshold, the first firing takes `max(1, delay − threshold)` clock units at unit cost. A comparison against the original delay takes one additional scan before applying that minimum. A recurring delay of −1 fires on the next scan. For an unconditional counter increment followed by a stage equality, add the remaining firings after the first, counting one scan per move.

The preferred search works on the earliest unmet safeguard first. It reserves the firing command for an action that can establish safety before the scan. An unconditional fatal branch leaves one fewer move. Working backwards from safety, each prerequisite consumes a recurring scan until the planner reaches the first firing. Earlier actions must spend strictly less than the remaining clock time in total. The search depth still counts commands.

For a zero-object or one-object verb the adapter looks for a single unconditional literal write to the scan's elapsed-time global in the syntax handler. All matching alternatives for the verb and arity must agree. A known zero cost preserves the countdown. Each recurring scan still consumes a move. Ambiguous, computed or conditional costs use a one-unit estimate. The planner rereads the queue after each command. Alternate search can explore other routes under the original depth limit, and both passes reject observed deaths.

The [scheduled fixture](../tests/scheduled.inf) has six clock units until a callback. `rush` uses all six before `secure` can run. The longer sequence `fetch / fit / secure` spends only three units and survives.

### Handwritten models

For isolated planner tests, use a [handwritten JSON model](../tests/plans/house.json) instead of the sidecar. Bind `story_sha256` to the original binary. Each entry of `rules` describes one possible effect path.

| Field | Meaning |
| --- | --- |
| `command` | One input line with actor and arguments already bound |
| `requires` | All of these [state atoms](goals.md#atoms) must hold before trying the command. An empty array enables it without prerequisites. |
| `effects` | One or more state atoms the command may establish |

Use separate rules for alternative guards. Effects and requirements match by parsed identity, so an unambiguous short name and its object number agree. A comparison such as `global:2>0` needs a writer indexed under that same comparison. The planner does not infer inequalities. Use `all` or `any` to combine target atoms in a goal file. Express negative targets directly with atoms such as `clear`. Text, instruction hits and endings can still constrain replay through the goal file's safety conditions.

### Search and limits

At each prompt, walk backwards from unsatisfied targets through the index of writers. Queue missing guards breadth first so a cycle cannot displace a shorter dependency path. Stop a path when it needs more commands than remain. Try enabled writers once per distinct input line in model order. The [breadth-first search](search.md) keeps exact VM states, evaluates guards again at each successor and checks the full route from a fresh start.

This can miss solutions when a guard is too strict, a writer is absent, a useful detour has no modeled effect or a command establishes several successive dependencies at once. An incorrect prediction can waste work, but cannot mark a goal as reached. Failure reports exhaustion of the modeled search within its limits.

## Earlier survey of ZIL text

I inspected the dezorkify predicates quality run alongside revision `0cafccf`. Of 48 recovered files, 41 target V3–V5. These are builds, including variants, and differ from the [catalog](infocom.md). Count each file once per row by the presence of top-level declarations.

| Declaration in the 41 files | Files | Consequence |
| --- | ---: | --- |
| SYNTAX | 40 | Start with verb frames. The exception is checkpoint. |
| ROOM | 39 | A room-only loader loses Sherlock and Beyond Zork. |
| GLOBAL PRSA | 37 | An action number often connects syntax to tests. |
| GLOBAL PRSA, PRSO and PRSI together | 18 | Requiring named direct and indirect arguments would exclude 23 builds. |
| GLOBAL HERE | 3 | Obtain location independently where necessary. |
| GLOBAL WINNER | 3 | Actor identity needs evidence at the call site. |

Presence says nothing about completeness or correctness. To repeat the count, select entries in the quality report by version, open each corresponding `recovered/recovered.zil` and match lines beginning with `<SYNTAX `, `<ROOM ` or `<GLOBAL NAME ` in this writer's output. Keep the report's story SHA-256 and the ZIL digest with each result. [Binary measurements](premise.md) provide independent checks for specific matching stories. Subtracting totals across the two samples would be misleading.

## Four tests for the interface

### Zork I 119/880429 — find a writer through dispatch

Behind House (85) has west and inside exits to Kitchen (27) through window 243. Its parent is 48. Both rooms list it in property 5. A generator limited to children of the current room misses the window. Object 213 also names a window.

Three OPEN syntax lines map to action 46. Following only V-OPEN misses the relevant implementation. In R592E the actor, its parent, the preaction, the indirect object and the direct object's container can all intervene before the direct object and the default action. The dispatcher restores the argument globals afterwards. At object 243, property 17 selects RA39A. OPEN and CLOSE both write G47 and call R9DB6 with 243. Only OPEN with bit 11 clear sets it. CLOSE with the bit set clears it. G47 alone would predict passage after closing the window.

Use this as the first end-to-end case. Join the exit's OPEN condition to the actual attribute number, specialize the helper at this call, and generate the one-object form in scope. Preserve the earlier handlers as possible interruptions. Test passage in both directions of the bit change.

### Suspended 8/830521 — bind the actor

PLUG is a synonym of LINK. Four syntax lines lead to action 71. Objects 144 and 145 share the name Whiz. R61C6 selects G114 and derives G196 from the object tree. In V-LINK, G114 must be 144, G190 must be zero and G127 must be one of 18–21 or 189 to reach the room tests. In room 143 the result is G190 = 3. Another argument can produce a true return with no such write. V-UNPLUG can clear G190.

Keep the addressee separate from the two object slots and retain the original numbers even when a comparison prints as an integer. The solver needs the binding during dispatch and the effect at the next prompt. The [robot goals](../tests/goals/robots.json) use this story's digest. The catalog's Mac release has a different digest despite the same release number.

### Planetfall 39/880501 — follow a queued write

R5C30 finds or allocates a six-byte record by callback in word 2. R5C1C writes the delay in word 1. The caller enables word 0. R5C6E scans enabled records, subtracts G133 from ordinary nonzero delays and invokes the callback when the result is at most one. A delay of −1 invokes it on each eligible scan.

The initial queue contains R5822. Its first invocation schedules R7664 with a delay of 240 plus RANDOM(90). R7664 requeues itself with −1 and increments G39. At stage 1 it sets bit 11 of bulkhead 182. At stage 3 it clears bit 11 of bulkhead 182. At stage 5 the departure path enables R7B24 and disables R7664. Being in safety web 230 bypasses a random hazard. The earlier partial order is to get through the bulkhead before closure and into the web before departure. A fixed count of player commands cannot be read from the delay.

Track the record and clock alongside object changes. Two snapshots with identical objects and globals can differ in the queue, which [world-globals](search.md#state-keys) omits. The catalog pins release 37. To reproduce the pod test, use a private copy of release 39 and its matching sidecar. The room goal covers entry only. For a safe landing, R7B24 tests whether the player is in the web. One branch calls the death routine and the other sets G216 to 15. The second goal lets the planner infer the web action from that branch.

```sh
umask 077
dezorkify zil target/planetfall.z3 --ir target/planetfall.json >target/planetfall.zil
target/release/invisisolver target/planetfall.z3 --plan target/planetfall.json 'room=Escape Pod' 11 1 100
target/release/invisisolver target/planetfall.z3 --plan target/planetfall.json global:216=15 24 1 100
```

For the seed sweep, vary the seed from 1 through 100 with the same goal, depth and budget. The [synthetic queue](../tests/plans/timer.json) and [test story](../tests/scheduled.inf) exercise a different record layout and command vocabulary in CI.

### Sherlock 26/880127 — retain unclassified exits

221-B Baker Street (38) appears as OBJECT under 152. North and south carry 71 and 61. West and in each carry the sequence 111, 0, 35. Objects 111 and 35 are the entry hall and front door. These are candidates for a destination and door. Verify the property reader and the door test before treating the edge as traversable. The [Sherlock layout](premise.md#exits) is an independent lead. Beyond Zork also has zero ROOM forms, but its mutable exits need separate treatment.

## Original-story checks

I matched the report hashes to [the two fixture hashes](../tests/fixtures.sh) and used the existing solver at seed 1. Each row starts fresh. Slashes separate input lines. These checks confirm observable consequences. They do not establish which handler ran.

| Story | Input | Observed with room search or `--check` |
| --- | --- | --- |
| Zork I | north / east / open window | `set=#243,11` first holds at step 3 |
| Zork I | north / east / open window / west | Room search reaches Kitchen at depth 4 |
| Zork I | north / east / open window / close window / west | Final room Behind House, bit 11 clear on 243, G47 still 1 |
| Suspended | whiz, plug in pedestal | `global:190=3` first holds at step 1 |
| Suspended | help | Same goal at step 1 |
| Suspended | whiz, plug in pedestal / whiz, unplug | Final G190 is 0 |

The second way to connect Whiz matters for planning. V-HELP contains another write of 3 when Whiz is in 143 and disconnected, subject to an earlier operational check. Indexing every writer of a goal finds a candidate a search starting from synonyms of PLUG would miss. Equal G190 does not imply equal successor states.

## Remaining work

[The first IR export](https://github.com/anarkiwi/dezorkify/pull/85) supplies identities, dispatch candidates, control flow and effects. Further work includes following longer call chains, identifying vocabulary through parser reads, resolving scope at each prompt and resolving more complex callback guards, cancellation and computed clock costs.

Compare literal search builds on both [Stoneburner suites](stoneburner.md) with `--protect-work`. Test generation separately with no input commands. Check alternate writers, wrong actors, closed exits and different queue states. Measure candidate coverage and false predicted effects independently of replay success.

## Milestone search

Use the [oracle](oracle.md) as a temporary source of objectives. Supply the recovered model from the build above. The search reads no walkthrough or script. Keep generated commands and traces private.

```sh
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --scaffold target/zork1.json tests/oracles/zork1.json 600 1 10000 >target/scaffold.json
jq '{passed,executed,pruned,blocked,met:.verdict.met_at}' target/scaffold.json
jq '{seed,inputs}' target/scaffold.json >target/run.json
"$solver" target/zork1.z3 --oracle tests/oracles/zork1.json target/run.json
```

Replace `--scaffold` with `--execute` to pursue [intermediate targets](oracle.md#execution-within-a-milestone) and prefer progress through them among routes with equal milestone counts. Both modes enforce machine deadlines and invariants. Inspect `.verdict.execution` for the transitions on the selected path.

Depth limits the commands on one path. The budget counts commands across branches. Both invocations return status 1 for an incomplete route. Search reports the first route with the highest milestone count if it stops at the budget, depth limit or an empty frontier. The solver replays the selected inputs from a fresh VM. Only a passing verdict counts as success.

At each prompt the planner works backwards from `require` through viable alternatives and unmet `after` gates. Independent goals can compete for the next action. `strategy_after` deviations appear in the verdict and leave branches open. Active obligations also supply targets. The solver asks the model for commands that can produce the target facts, including navigation and preparation. It saves alternative commands with the VM snapshot and the path’s oracle history. The queue favors new object configurations and retries of relevant random actions, then milestone progress and estimated access cost.

The monitor checks the full predicates after every input. Search prunes observed deaths, forbidden states, failed obligations and impossible required gates. Command generation is incomplete. For example, it can aim for direct containment to satisfy a nested containment test. It cannot infer an action solely from an ending, text or instruction address. It expands line prompts only. A ready milestone means its ordering constraints permit it, even when its only known writer lacks a command.

Set `INVISISOLVER_TRACE=1` to log attempted paths, story responses and milestone times to standard error. Redirect this stream to a private file.

### Causal scheduling

`--causal` is an experimental extension of `--execute`. It accepts the same objectives and uses the same replay checker. The planner builds a dependency graph from grounded writers. Each writer needs all its guards. Only requirements shared by every alternative writer propagate to the target. A worklist computes this closure through cycles. A state's `via` filters the final writers. For V3 syntax slots with an unrestricted search mask or inventory access, the planner also considers carried objects. This keeps the oracle's `here` test specific to objects directly in the room.

At each prompt, the planner evaluates nested predicates in the VM. It can pursue any missing member of a conjunction. A satisfied disjunction needs no further work. Only common prerequisites of alternative branches receive protection. The planner also looks ahead to required goals still blocked behind ordering gates. The planner checks possession, flags and live requirements again on each turn. A lost live milestone keeps its original timestamp for ordering. When an active execution machine uses a borrowed object, the scheduler favors that task before restoring the object.

A `contents` target that can be satisfied by reducing the count generates release commands for direct possessions with a grounded pickup action. A failed player pickup can also suggest unloading when the acquisition is still a candidate. The scheduler considers tools from completed execution targets and reserves objects referenced by outstanding tasks, including their containing objects. It recomputes pickup routes from the current location of each object. A failed pickup alone cannot distinguish weight, capacity, access or randomness. Only VM replay confirms a transfer.

The causal queue gives priority to recovering a previously achieved state target when its machine returns to that state. Active deadlines and safety preparations retain priority. To recognize repeated decisions, it compares the status room, locations of target items, available commands, goal facts, milestone history and machine states. This affects queue order only. Snapshot deduplication still uses the full VM state and obligations.

Commands that contradict another goal's prerequisites can be deferred. When two objectives want incompatible values, `strategy_after` can break the tie. The scheduler orders candidates by active response and state deadlines, preparation, threats to held facts, conflicts, shared first actions and estimated travel. The location of the player can change during routing. Inferred dependencies affect priority only. Unmodeled writers, stale facts, randomness and alternative routes can defeat these estimates. Only the declared constraints and actual VM observations establish a violation.

### Checking command coverage

Replay a hand run from [the oracle instructions](oracle.md#replay) or a complete search report. Keep the resulting records private.

```sh
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --explain-run target/zork1.json tests/oracles/zork1.json target/run.json >target/coverage.json
jq '{summary,missed_transitions}' target/coverage.json
jq '.milestones[] | select(.coverage=="none") | {id,at,gap,target,candidates}' target/coverage.json
```

Each input lists the suggestions at the preceding prompt, using the remaining recorded length as the planning horizon. `prerequisites` lists common writer guards. The input's `conflicts` and `threats` describe ordering preferences and potential loss of live facts. A route input has no milestone completion or premature observation. Route coverage compares lines directly, ignoring case and outer whitespace. Parser synonyms can produce a mismatch.

For each milestone reached after opening, `literal` records a suggested command that matched the input. For a different command, the checker restores the preceding snapshot in a separate VM. An `alternative` must achieve all milestones completed on that input and pass the immediate safety and ordering checks. A `shared` transition uses a command proposed for another milestone completed on the same input. The checker continues the original recording. A successful substitute may change later events. Coverage at a prompt does not establish that the solver can reach that prompt independently.

Inspect `missed_transitions` for observations without a verified command. `no_candidates` means the planner had a target but supplied no command at that prompt. `not_suggested` means the available suggestions failed to explain the observation. Unreached or blocked goals appear separately in `milestones`.

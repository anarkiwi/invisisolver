# Planning from recovered ZIL

Use [dezorkify's recovered ZIL](https://github.com/anarkiwi/dezorkify/blob/0cafccf/docs/zil.md) to answer two questions at a prompt. Which story operations could establish the next [declared goal](goals.md)? Which words could cause the parser to invoke them? Search still executes commands on the original story. The experimental planner consumes grounded rules. Automatic extraction from [dezorkify IR](https://github.com/anarkiwi/dezorkify/issues/84) is pending. The runtime still pins dezorkify v0.3.0.

Start with **one missing effect**. A blocked exit gives us an object and a bit. Look up writes to that bit, bind helper parameters at their callers, follow dispatch back to syntax, and try the resulting commands from the current snapshot. Keep the command and its actual successor together. Use the same process for a missing guard. A second implementation of the parser or VM would have to duplicate all the interactions below.

## Experimental planner

Run both goals against the same [handwritten example](../tests/plans/house.json) after [building and preparing fixtures](../README.md#build).

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 --plan tests/plans/house.json room=Kitchen 4 1 4
"$solver" target/zork1.z3 --plan tests/plans/house.json goals=tests/goals/mailbox.json 3 1 3
```

The last three arguments limit route length, select the seed and limit VM commands spent searching across all phases. Replay is separate. The two examples exercise navigation and a final condition that requires undoing an earlier action.

### Input to the planner

The JSON model is an invisisolver fixture format. A future adapter can construct the same rules directly from recovered syntax and effects. Bind `story_sha256` to the original binary. Each entry of `rules` describes one possible effect path.

| Field | Meaning |
| --- | --- |
| `command` | One input line with actor and arguments already bound |
| `requires` | All of these [state atoms](goals.md#atoms) must hold before trying the command. An empty array enables it without prerequisites. |
| `effects` | One or more state atoms the command may establish |

Use separate rules for alternative guards. Effects and requirements match by parsed identity, so an unambiguous short name and its object number agree. A comparison such as `global:2>0` needs a writer indexed under that same comparison. The planner does not infer inequalities. Use `all` or `any` to combine target atoms in a goal file. Express negative targets directly with atoms such as `clear`. Text, instruction hits and endings can still constrain replay through the goal file's safety conditions.

### Search and limits

At each prompt, walk backwards from unsatisfied targets through the index of writers. Queue missing guards breadth first so a cycle cannot displace a shorter dependency path. Stop a path when it needs more commands than remain. Try enabled writers once per distinct input line in model order. The [breadth-first search](search.md) keeps exact VM states, evaluates guards again at each successor and checks the full route from a fresh start.

This can miss solutions when a guard is too strict, a writer is absent, a useful detour has no modeled effect or a command establishes several successive dependencies at once. An incorrect prediction can waste work, but cannot mark a goal as reached. Failure reports exhaustion of the modeled search within its limits. The examples test rule selection and replay. They supply the commands and dependencies by hand and do not measure recovery accuracy.

## What the writer exposes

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

R7664 starts with a delay of 240 plus RANDOM(90), requeues itself with −1 and increments G39. At stage 3 it clears bit 11 of bulkhead 182. At stage 5 the departure path enables R7B24 and disables R7664. Being in safety web 230 bypasses a random hazard. The earlier partial order is to get through the bulkhead before closure and into the web before departure. A fixed count of player commands cannot be read from the delay.

Track the record and clock alongside object changes. Two snapshots with identical objects and globals can differ in the queue, which [world-globals](search.md#state-keys) omits. This is a static example. The catalog pins release 37, so recover that binary again before testing any bindings.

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

## Requests for dezorkify, in delivery order

1. **Export the recovery result beside the ZIL.** Offer a versioned Rust value and a JSON serialization from the same recovery pass. The current `zil` entry point returns text. Include story digest, release, serial, version, producer revision, recovery options and emitted file digest. Map form spans to original instruction ranges or data offsets, allowing many-to-many relationships and synthetic forms. Expose original object, property, attribute, global slot, dictionary, routine and action IDs separately from display names and relocated indices. A consumer should be able to join the OPEN test, its three syntax lines and a VM trace after a writer rename.
2. **Expose bindings and ordered dispatch.** For each syntax alternative include aliases, prepositions, arity, slot search flags, preaction and action. Link object vocabulary, scope lists and routine properties to their readers. Report actor, room and argument candidates separately, with supporting stores, loads, call arguments, phase and short-circuit edges. Keep alternatives when recognition is partial. A Suspended test should distinguish the two Whiz objects and expose where G127 is bound even if no PRSO label is printed.
3. **Link structured conditions and effects to existing evidence.** Reuse [facts](https://github.com/anarkiwi/dezorkify/blob/0cafccf/docs/facts.md) and [idioms](https://github.com/anarkiwi/dezorkify/blob/0cafccf/docs/idioms.md) for target sets, table origins and exit readers. Supply ordered branches, taken polarity, joins, calls, returns, reads and writes with base, index, width and value operands. Mark unresolved indirect calls and possible clobbers. Preserve raw property bytes when a typed exit cannot render. Test that Sherlock's west record survives and that the Zork I helper's set and clear have different guards.
4. **Recover recurring table operations.** Connect registration, ticking, indirect invocation, replacement and cancellation through the same record fields. Include units only where established. Planetfall should link R7664 to the scan and R7B24, retaining the random delay and repeat sentinel. Report unsupported patterns explicitly.

Each record needs its evidence and whether it is established, a candidate or unresolved. Start by exporting identities and origins for a single dispatch path. This lets invisisolver check the bindings against VM observations while the broader recognizers mature.

## Work in invisisolver

* Recover once offline per story and producer configuration. Reject mismatched digests. Read the emitted subset of ZIL as structured forms, retaining spans and unknown forms. Use the export for identity and control flow. Keep LLVM and the recovery plugin out of the per-turn loop.
* Build a reverse index from a fact such as `attribute(243,11)=true` to guarded writes, then to callers and command frames. Preserve alternatives, earlier exits and side effects. Bound recursive expansion by revisited fact and binding pairs. Stop at unknowns and try the candidate in the VM. Keep literal commands available.
* At a prompt, evaluate known guards against the snapshot, generate scoped phrases and actor prefixes, then record the actual binding, effect and next prompt. A handled command can refuse, a callback can undo a write and a clarification can consume another input. Use exact states and fresh replay for verdicts. Leave key and timed input to native tests until search supports them.
* Measure binding accuracy, candidate coverage of held-out commands by effect, false predicted effects and VM commands to a verified goal separately. Include alternate writers, wrong actors, closed exits and different queue states. Keep scripts as evaluation evidence. For a policy experiment freeze both [Stoneburner suites](stoneburner.md) with `--protect-work`, compare ordering on identical commands against exact search and inspect each loss. Test generation separately with the target phrase withheld. Changing the command set changes the search problem.

# Experimental destination routing

Use `--navigate` for a single destination. Use `--destination` to route between objectives in a [milestone graph](oracle.md). Both commands start at boot, execute every command in the VM and judge the returned route in a fresh VM. Neither needs a puzzle domain.

## Run

Prepare the [release binary and recovered IR](solve.md#verify-the-catalog-subset). Keep the reports private. The final three numbers are the maximum commands on one branch, seed and total command probes across branches.

```sh
set -eu
umask 077
solver=target/release/invisisolver
"$solver" target/stories/zork1 --navigate target/ir/zork1.json \
    room=Kitchen 10 1 100 >target/kitchen.json
"$solver" target/stories/suspended --navigate target/ir/suspended.json \
    'within=#155:Middle Supply Room' 20 1 100 >target/waldo.json
jq '{passed,executed,inputs,navigation:.search.navigation}' target/waldo.json
```

Supply a single [goal atom](goals.md#atoms) such as `room=NAME`, `here=OBJECT` or `in=ACTOR:ROOM`. A nested containment goal can use the oracle's `within` predicate. Use unambiguous names or object numbers from the matching release. For an object acquisition, the planner looks up its current location and tries the corresponding transfer. Hand-written rules support goal regression. Graph routing needs recovered V3 exits and actor bindings.

A destination is achieved only if the final predicate holds. On failure the solver returns exit status 1 and a partial JSON report when available. A single objective can leave the best route empty. Inspect `executed`, `blocked` and `search.navigation`. The standalone mode excludes recognized death banners. Supply an oracle with `--destination` for additional forbidden states and deadlines.

## Routing

The experimental planner shares the V3 world graph with [causal search](zil.md#actors-routes-and-containers). It computes reverse hop counts from each requested destination on demand. A* uses these as lower bounds on the modeled graph, with one command per exit plus any required setup commands. Actor interceptions, gate flags, global tests, possessions and capacity affect traversal. The ordinary policies keep their original Dijkstra ordering.

At a prompt the planner shares route queries by actor, source, destination and protected cargo. It records the expected room or setup predicate for each suggested first command. When several journeys share a first command, an active destination takes precedence, followed by shorter routes. Continuing towards the same destination breaks ties between equally ranked travel commands. The planner reconsiders other jobs and safety conditions at every prompt.

Successful steps provide evidence for directed crossings. Across prompts a cached walk can be reused if every edge has been witnessed for that actor, all modeled guards still allow immediate passage and the walk matches the optimistic hop bound. A failed or unsafe step revokes that edge's evidence. A cache hit saves graph work. The VM still runs and charges every input. No room-only state merge is used for deduplication.

For a refused move, the planner tests an alternate path with the edge omitted from that query. It also checks whether a branch tested a local or carried object's attribute for which the actor has a known action. The tested byte and literal bit must match. This evidence suggests a setup action. The planner checks the resulting predicate and verifies the next move separately. It keeps the original move available. A stalled branch can regress unmet exit predicates through the ordinary command index.

## Measurement

Compare the two policies with [the progress benchmark](progress.md) on the same release, IR, seeds and budgets.

```sh
for game in zork1 suspended; do
    for policy in causal destination; do
        set --
        if [ "$policy" = destination ]; then set -- --destination; fi
        python -m tools.progress "target/stories/$game" "tests/oracles/$game.json" \
            --model "target/ir/$game.json" --seeds 1 2 3 --budgets 100 1000 10000 \
            "$@" >"target/$game-$policy.json"
    done
done
```

[Parser diagnostics](parser.md#observe-a-destination-search) expose dispatches and unresolved commands under `search.parser`. [Refusal recovery](parser.md#recover-from-a-refusal) uses VM observations to propose prerequisites and reports skipped retries under `search.recovery`.

`search.navigation` counts observations across the full search, including abandoned branches.

| Field | Meaning |
| --- | --- |
| `queries`, `memo_hits`, `cache_hits` | Nontrivial requests, same-prompt reuse and cross-prompt reuse of witnessed walks |
| `modeled_rooms`, `modeled_edges` | Recovered rooms and directed exits |
| `visited_rooms`, `verified_edges` | Distinct endpoints observed on safe crossings and currently trusted actor-specific edges |
| `verified_steps`, `arrivals`, `continuations` | Successful moves, destination arrivals and attempts continuing a previous journey |
| `failed_steps`, `unsafe_steps` | Mismatches and attempts interrupted by a death, violation, termination or key prompt |
| `observed_gates`, `gates_resolved` | Candidate actions inferred from branch reads and verified setup steps including modeled gates and unloading |
| `unreachable`, `blockers` | Failed graph searches and the union of candidate conditions by actor and target across those attempts |

A listed condition may apply to just one route or one snapshot. An empty list means the graph found no usable route with an identifiable missing condition. Neither result proves impossibility. Scripted transport, unmodeled action bindings and cooperating actors can require additional planning.

### Development comparison

With the two catalog stories, checked-in oracles and a depth bound of 600, causal and destination search retained the same milestones by count and the same score in all 18 paired runs. Each cell gives retained milestones for seeds 1, 2 and 3, in order. No run won.

| Story | 100 probes | 1,000 probes | 10,000 probes |
| --- | --- | --- | --- |
| Zork I (48 milestones) | 4, 3, 4 | 20, 15, 9 | 32, 30, 21 |
| Suspended (9 milestones) | 4, 4, 4 | 4, 4, 4 | 4, 4, 4 |

At 10,000 probes on Zork I seed 1, the navigator visited 90 of 111 modeled rooms across branches. Of 1,195,635 route requests, 628,608 reused a same-prompt result and 259,693 reused a witnessed walk. The last milestone gain came at probe 7,230 with destination routing and 7,194 with causal search. Route reuse alone did not improve the best replay.

Suspended last gained a milestone at probe 23. The camera and fuse objectives are ready by ordering. A standalone request for Poet to acquire the camera reports no usable route to the Biological Laboratory and no identified missing condition. This is a case for investigating transport and handoffs.

The [addressed actor test](../src/plan/ir/tests.rs) isolates a missing hatch guard. Destination search recovers in four probes after a refusal. Causal search misses the goal at the same budget. This case demonstrates guard recovery separately from the full-game comparisons.

## Recover from a premature milestone

A version 2 oracle can reject the first occurrence of a milestone if its predecessors are missing. When this makes victory impossible, destination search returns to the parent snapshot. For an all-of predicate it looks for a one-command way to invert a flag already satisfied at the parent. A successful reversal can allow the original route to proceed without triggering the milestone too soon. The next expansion recomputes the goals from the VM. The planner excludes the failed command and prevents recursive repair of a repair.

`search.ordering_repairs` counts extra commands queued this way and is omitted at zero. Each attempt consumes the regular command budget. [Campaign measurements](campaign.md) include the effect on replayed milestones.

## Actor-relative routes

For addressed actors, the direction property reader can identify a separate current-room global. The planner checks that a conditional exit tests this room against its source before using the edge. A guarded global can be enabled by carrying a tool to a location and operating a control. The planner derives the item, control, rooms and action from the handler's tests and writes. A vehicle handler that moves the actor inside and then moves the vehicle to a room can connect otherwise separate groups of rooms. The vehicle must be present at departure. After arrival the planner can leave the vehicle before the next crossing.

`search.navigation.vehicle_crossings` counts verified crossings on these vehicle edges across the search. Unsuccessful routes can still appear in `blockers`. Dynamic destinations without recovered constant origins need separate support.

For an active exact counter target, including preparation, destination search gives a repeated command priority when both ends of a guarded transition match the live VM snapshots and the value moved toward the target without overshooting. The command must still be suggested. `search.counter_continuations` counts such expansions and is omitted at zero.

## Room redirects and moving vehicles

In destination mode, a room handler may move an actor away unless a particular object is in the room or carried. The planner watches for the guarded handler site during a route. If the actor ends up elsewhere, later attempts to reach an item in that room can first retrieve the protective object.

An actor can board a portable vehicle when a matching parser action moves the actor inside. The planner checks for possessions whose presence leads to removal of the vehicle and offers to release them first. Boarding competes with unfinished preferred predecessors and ready live goals. Departures can use a table lookup feeding the room setter. When an active queue callback advances through a sequence of rooms containing the requested item downstream, the planner can spend turns following that sequence. The solver checks the current room, vehicle, callback and target again at each prompt. An exit from the vehicle requires the room attribute tested by the exit handler.

## Shared cargo and timed controls

When an unfinished placement temporarily displaces a live objective, the queue can credit that objective during staging. For a shared container, another member of the same load must already be staged or held. This affects queue order only. A fresh replay must still satisfy every live objective at the end.

An exit global set by a room handler can be stale immediately after a drop. At departure, the planner checks for a handler that initializes the global and clears it under a carried-object test. It can then plan an empty-inventory crossing and retrieve active protective equipment on arrival.

For a cumulative counter with an exact target, the planner looks for a queued routine that rebuilds a per-turn rate and adds it to the total. It can trace a measured value back to a table setting, invert offsets tested in a later phase, and clear switches that increase the rate. Commands use the recovered numeric parser bounds and live room access. `search.control_offers` counts expansions that prioritize these commands. The remaining commands stay on the frontier.

## Coordinating repairs and reaching an ending

A terminal call guarded by multiple flags can require several earlier commands. The planner starts from a routine that writes a requested global and checks the direct-object handlers that can call it. It recovers flags set by a shared action, the placement and global tests they have in common, and the live selectors for the direct objects. It reads the selectors again at the current prompt. An exchange action must update the requested global from its indirect argument and move that argument into the original object's parent. The parser's possession requirements determine which form is usable.

The planner can send a replacement with an actor who already needs to visit its destination. It can also recognize a travel command that writes a destination into an actor's own record. When independent actors have room goals, one can travel while the other works. For an elevated pickup, matching reads and writes of the actor's property identify the support, how to use it, and when to retrieve it. A collective order uses a recovered actor assignment, marker and conjunction. The participants must pass the handler's status tests. The VM checks each command.

`search.interlock_offers` counts expansions that prioritize an inferred order or repair. These offers are provisional. Different bindings, a rejected command or a change in the actor's inventory can still prevent success. Only a fresh oracle replay establishes a win.

A room handler can also jump directly to an ending address when a particular action is issued. Once the required milestones are complete, the planner can route to that room and submit a matching zero-argument verb. A rejected activation can make a carried safeguard unusable. When another carried item supplies the same active attribute, the scheduler can keep that item available until its live placement is restored.

## Experimental exploration

Use the [ending-only oracle](campaign.md#what-the-solver-receives) to measure coverage without puzzle instructions. Both modes accept the same arguments as `--destination`. They keep the VM, safety checks, exact duplicate detection and replay judge.

```sh
game=zork1
umask 077
jq '.milestones=[{"id":"boot","reach":{"not":"death"}}] | .require=["boot"]' \
    "tests/oracles/$game.json" >"target/$game-end.json"
target/release/invisisolver "target/stories/$game" --explore-once \
    "target/ir/$game.json" "target/$game-end.json" 600 1 10000 >"target/$game-once.json"
```

The first pass reserves each command once per origin room. An addressed move uses its actor's room. Commands without a route use the status room. The scheduler can also try a modeled direction from each actor's current room when the edge needs no preparation. The VM checks the actual arrival. Under parser observation, a command gets another priority offer when any object attribute it tested has a new starting value at that origin. Tests can include background activity. The scheduler records individual attributes independently, so combinations, timers and random events can escape this projection.

- `--explore-once` stops before the first deferred bucket. A report with `blocked.reason` equal to `novelty` has untried work. The mode can miss a winning path.
- `--explore` continues with deferred planner commands under the remaining budget. A retry can expose additional first-pass work. Both modes omit redundant speculative moves. Neither mode proves that all paths have been searched.

Read `search.exploration.first` and `changed` as counts of priority offers. `local_offers` counts the subset supplied by speculative movement. `local_repeats` counts extra movement offers withheld. `deferred` counts ordinary commands placed in the lower priority queue and `retried` counts those executed. Offers can remain pending at termination.

For V3 score objectives with equality or a lower bound, a higher score breaks ties between otherwise equally advanced partial runs. Coverage counts accumulate across branches. The replay uses only the selected inputs, which can be empty when no tracked objective advanced.

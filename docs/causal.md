# Backward planning for ZIL stories

Run the [setup steps](../README.md) before these examples.

```sh
export RAYON_NUM_THREADS=8
solver=target/release/invisisolver
$solver target/zork1.z3 --analyze > target/zork-analysis.json
$solver target/zork1.z3 room=Kitchen 4 1 --graph --causal --explore
$solver target/zork1.z3 deposit=1 55 1 --strong --causal --explore
$solver target/suspended.z3 in=tres:Poet 3 1 --strong --causal --actors
$solver target/suspended.z3 'in=tres:Poet;quart:Sensa' 6 1 --strong --causal --actors
```

## Recovering commands that could change a goal

Starting at each action routine, the [IR analyzer](ir.md) visits branch targets and follows direct V3 calls. It records argument bindings, initial locals, return destinations and continuations. A work queue propagates possible writes and unresolved effects back to callers until no summary grows. This handles recursion without unrolling the stack.

The JSON report includes these fields.

* `lifted.summaries` uses routine header byte addresses as keys. Each entry lists direct callees, zero-based global write indices, object movement instruction addresses and unknown effect sites. Indirect calls, writes through computed addresses and unsupported operations can hide other effects.
* `insertions` joins grammar rows to reachable `insert_obj` instructions whose source references a global and whose destination is a global or literal object. The pickup form uses globals 72 and 130 in Zork I, and 127 and 114 in Suspended. These are extracted from the two fixture releases. No global number is supplied to the planner.
* `objects` gives initial object IDs, names, parents and raw property bytes for direction codes. The planner uses the live first prompt for its map.

A one-object form moving the same source global as a two-object form, with a different destination global, suggests a pickup and placement pair. When the grammar identifies pickup handlers, the planner also requires the one-object movement to match a source and destination from those handlers. This excludes unrelated moves of the actor. These are possible effects. An individual handler may branch away from the insertion, or another routine may intercept the command.

## Building and checking a proposal

The planner builds reverse adjacency lists for rooms sharing the starting room's parent. It recognizes one-byte destinations, four-byte conditional exits and five-byte door exits. Reverse breadth-first searches compute relaxed travel distances. An exit condition can still prevent traversal.

For a containment goal, follow the object's current parents to its room. Propose movement toward that room, opening a relevant door or container and picking up the object. If placement is required, include the trip to the destination and the placement action in the remaining cost. For a deposit, complete a carried treasure's delivery before collecting another. Deposit search starts with a small horizon and jumps to the next deferred cost or extends an exhausted horizon by one turn. For simultaneous robot orders each unmet relation contributes possible actions at the current prompt.

The planner intersects proposals with the existing generator before [symbolic execution](symbolic.md). The VM evaluates each retained command and the graph solver checks the goal. Strong policies require all modeled outcomes of the selected command to win. Commands during live replay are never forced. The `causal` flag in each [fact pass](graph.md) distinguishes guided search from fallback.

## Checks and limits

The table counts VM turn executions across passes, excluding live replay. Generated command sets, depth and seeds match the examples above.

| Goal | Mode | Turns in replay | Symbolic alone | Causal |
|---|---|---:|---:|---:|
| Kitchen | Seeded | 4 | 20,760 | 17 |
| Poet holds tres | Strong | 3 | 63,630 | 4 |
| Poet holds tres and Sensa holds quart | Strong | 6 | — | 120 |
| One treasure in the case | Strong | 12 | — | 34,159 |

The single-robot proposal encounters no random draws. The deposit run exercises synthetic outcomes. These counts measure command selection on specific goals. They give no bound on full-game search.

A successful proposal can miss shorter solutions. For single-player searches with a wait verb, an exhausted nonempty guided pass can retry with waits alongside other proposals. Experimental [temporal search](ir.md#temporal-search) also tries a separate pass using callback guards and grammar-derived actions for entering and leaving containers. This pass can run even when ordinary regression produces no commands. If guided search fails, the solver restarts with all generated commands and the original horizon. Unsupported goal and generator combinations use ordinary symbolic search. Resource limits still abort the search and apply across attempts. The fallback test uses a compound command that traverses two rooms in one input.

Computed exits, lighting, hidden switches, other actors' prerequisites and novel ways of transporting objects can require commands outside the proposal. A seeded two-deposit attempt with a 25-turn budget reached the graph state limit. The existing novelty modes remain available for broader exploration.

## Interdependent goals

Use the experimental `--subgoals` policy with `--graph` or `--strong`. It includes symbolic execution. Each clause must hold at the same prompt. Clause order does not specify execution order.

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 'state=closed(small mailbox);carry(leaflet)' 3 1 \
  --graph --subgoals --zil --frotz
"$solver" target/zork1.z3 'state=carry(brown sack);carry(clove of garlic);closed(brown sack)' 8 1 \
  --graph --subgoals --zil --frotz
"$solver" target/suspended.z3 'in=tres:Poet;quart:Sensa' 6 1 \
  --strong --subgoals --actors --frotz
```

The mailbox starts closed. Access to the leaflet introduces a temporary need to open it. Opening it makes the final closure clause unsatisfied. Taking the leaflet first and closing the mailbox afterward satisfies both. Closing too early leaves the access requirement in place. The graph preserves alternative orders and checks the entire conjunction after each command.

### Discovery and regression

* The planner reuses lifted object insertions, action templates and reverse room distances. For a three-byte routine exit it also considers literal room returns and the object attribute tests guarding those returns.
* In unary action handlers it looks for a unique direct-object variable and attribute set by `open` and cleared by `close`. It indexes other writes on that variable by bit and polarity. Required tests on the same object introduce further candidate prerequisites when a writer exists.
* Each VM prompt starts a worklist of current containment and attribute demands. Delivery can introduce a carrier, access to the object, access through nested containers, travel and placement or dropping in a room. A carrier change can require the old carrier to release an item. The worklist deduplicates shared requirements within one prompt. Moving an object or changing a flag can introduce different prerequisites at the next prompt.
* The planner considers commands for all pending branches together. For joint goals it checks individual actor travel against the remaining horizon. It never adds the distances of overlapping trips. For alternative targets it defers trips beyond the horizon. Only VM transitions establish effects. The graph solver checks all modeled outcomes in strong mode.

The first pass considers steps that shorten the relaxed room distance. If it fails, a second pass admits detours. For each alternate first step, breadth-first search checks whether a path can still reach the target in the remaining moves without revisiting the departure room. This can route around a blocked door. Real commands still have to work in the VM. Timed waits and unrestricted fallback follow if necessary.

Use `--facts=FILE` to distinguish guided passes (`subgoals` is true) from unrestricted fallback. Guidance is incomplete. The planner assumes English action templates, a recognizable ZIL object layout and a mostly static room map. It can miss indirect writers, hidden global conditions, detours, timing, capacity constraints and commands absent from the generator. It handles room, relation and deposit goals. Arbitrary ending text and PC goals use the existing symbolic fallback. A state or execution limit can stop a guided pass before fallback. No whole-game policy is promoted by this option.

See the [native comparison](corpus.md#native-subgoal-comparison) for case selection and replay checks.

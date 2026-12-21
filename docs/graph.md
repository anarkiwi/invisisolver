# Execution facts and policies

After building and fetching fixtures, run from the repository root.

```sh
export RAYON_NUM_THREADS=8
target/release/invisisolver target/timed.z3 VICTORY 6 123456 --strong --facts=target/lock.jsonl
target/release/invisisolver target/zork1.z3 room=Kitchen 4 1 --graph --explore
target/release/invisisolver target/suspended.z3 in=tres:Poet 3 1 --graph --actors
```

The [awhbitahl fact model](https://github.com/anarkiwi/awhbitahl/blob/a539757/docs/facts.md) motivates keeping execution witnesses for synthetic results. The Rust solver runs its own instrumented Z-machine. Each graph starts at the live first prompt. Workers restore snapshots and evaluate every generated command at each expanded prompt. With [symbolic reuse](symbolic.md), one VM execution can serve multiple prompts. They follow actual conditional jumps. Forcing an arbitrary jump could invent a route through a locked door.

* `--graph` follows the supplied generator state.
* `--strong` visits each possible positive-range RANDOM result. Each rerun fixes a prefix of draws and discovers the remaining calls by execution. The generator still advances. This covers calls whose existence or range depends on earlier results. Independent choices can overestimate uncertainty for seeded generators.
* Replay looks up the command again after each real prompt. It never forces draws.

## Joining states

Prompt keys retain VM control state, stack, frames and generator state. With fixed commands and text, room or PC goals, a pass tracks dynamic bytes read before their first write in each execution. When a turn reveals a new input byte, the solver adds it to the shared key and rebuilds from the root. This can separate previously joined paths, including paths with different counters. The reduction depends on the interpreter recording every relevant read. By default, host-side grammar, actor, treasure and containment logic uses full dynamic memory keys because it can inspect memory outside the trace. See [compact projection and graph reduction](extraction.md) for the optional alternative.

A command forms one edge to a set of successor nodes. Starting at success with cost zero, propagate costs backward. An edge qualifies when every distinct successor has a finite cost. Its cost is one plus the greatest successor cost. Each prompt takes its cheapest qualifying edge. The reverse queue processes each successor reference once per solve. An endless retry with a possible win has no finite guarantee. Search stops at the first complete policy within the depth bound, frontier exhaustion or a limit.

## Reading the JSON Lines file

`--facts=FILE` requires a new file. Node numbers are local to each pass. Earlier passes may contain invalidated joins.

* A header gives the pass, root, mode, depth and projected byte addresses (`live`).
* Each execution records source, command, target, dynamic inputs and final writes as address/value pairs, branch PC and next PC pairs, and random PC/range/result triples. The `forced` list is the synthetic prefix for this turn. An empty prefix can still descend from a synthetic ancestor.
* The `objects` field records [changes to links, attributes and property values](objects.md) across the turn.
* Policy rows give node, chosen command, cost and outcomes in the successful pass. Nodes 0, 1, 2 and 3 mean success, terminal failure, depth cutoff and root respectively.

The timed fixture requires two switches, two waits and an open command. Its possible draw sequences are [1], [2,1], [2,2] and [2,3]. The sixth command depends on the result. Omit `right` by passing `red blue wait open left` after the flags to see why a successful seed can lack a strong policy.

## Scope

The graph covers generated commands from the first prompt up to the search bound. Startup randomness is already resolved. Goal recognition and command coverage remain caller responsibilities. The solver aborts on more than 4,096 executions per command at a prompt, the configured prompt state limit per pass (default 50,000) or one million turn executions across passes. Large frontiers and JSON traces can exhaust resources earlier. A cutoff leaves solvability open.

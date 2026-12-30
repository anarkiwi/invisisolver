# Search

See [Planning from recovered ZIL](zil.md) for experimental planning with guarded rules.

The search looks for the shortest sequence of the given commands that reaches a goal. It is breadth-first: it types every command in every state of one depth before it goes a level deeper, and it keeps a state only if its key is new.

```sh
tests/fixtures.sh
target/release/invisisolver target/zork1.z3 Kitchen 4 1 north east 'open window' west
target/release/invisisolver target/suspended.z3 'Internal map reference -- Main Supply Room' 2 1 poet,n poet,e poet,s poet,w
target/release/invisisolver target/timed.z3 VICTORY 6 1 --world-globals red blue wait open left right
```

## Goals

| Goal | Reached when |
| --- | --- |
| text | the output of one command contains it. It can match incidental text |
| `@HEX` | a command runs the instruction at this address |
| `room=NAME` | a V3 story waits for a line with this room in its first global, whatever it prints |
| `goals=FILE` | the [declared goals](goals.md#search) are met in turn |

The search starts at the first prompt, or after the commands of `--from=FILE`.

## State keys

| Policy | Two states are the same when they agree in |
| --- | --- |
| `exact` (default) | all that a later turn depends on: dynamic memory, the call stack, the program counter and the random generator |
| `--world` | the object entries: parents, siblings, children and attributes |
| `--world-globals` | the object entries, the 240 globals and all state outside memory: the call stack, the program counter and the random generator |

`exact` finds the shortest route within the commands, depth and state limit. The other keys merge states that may differ in what follows, so they can miss a route that `exact` finds. `world` leaves out globals, properties, arrays and timers. `world-globals` leaves out properties and arrays. Use `exact` as the control when comparing, with [Stoneburner](stoneburner.md).

## Experimental pruning

[`--discovery`](discovery.md) learns when to retry a command from VM reads and writes. It prunes idle actions and player deaths before deduplicating the remaining states with the exact key. It can miss routes.

[`--guided`](guided.md) also groups similar prompts and gives priority to protective actions before a countdown fires. If that pass misses, it retries with the exact key and the remaining budget. The first hit can be longer than the shortest route.

## Execution

Each Rayon worker owns a machine of [dezorkify](https://github.com/anarkiwi/dezorkify) and restores states into it. The pairs of state and command of a level run in batches across the workers, and results are read in the order of the pairs, so the route does not depend on the number of workers. Routes are rebuilt from parent links. Random numbers follow the seed, and a state holds the generator.

A state where the story has ended or waits for a single key is not searched further.

## Limits

- A turn may run one million instructions. More is an error.
- A search keeps at most 50,000 states, or `--states=N`. More is an error. Memory grows with the pages that states do not share.
- Literal search needs every command it uses on the command line. The separate planner takes its commands from recovered ZIL IR or supplied rules.
- The exact key tells apart states that differ only in a counter or a timer, so the number of states grows quickly with depth.

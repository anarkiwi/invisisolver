# Search and replay

## Zork I

Fetch release 119 from the [historical source archive](https://github.com/historicalsource/zork1) after building.

```sh
curl -fL https://raw.githubusercontent.com/historicalsource/zork1/97b7b3d68c075dd9af7da499c3e9690ada3471fd/zork1.zip -o target/zork1.z3
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 Kitchen 4 1 --world
target/release/invisisolver target/zork1.z3 Kitchen 4 1 north south east west 'open window' 'enter window'
```

The archive's .zip file contains raw Z-code. The first example searches the dictionary and the second restricts the command set while retaining exact states. Both seek a location description. Neither establishes a full-game win.

## Execution

`prepare.sh` extracts a pinned [encrusted-heart](https://github.com/bkirwi/folly/tree/97f5813086a9adabb70114b12aa5a2073458bc91/encrusted-heart) and applies `vm.patch`. The instruction callback can stop before dispatch. Replay logs READ and RANDOM addresses, breakpoint hits, and status. A text goal matches within a single output interval, including an ending or the opening screen. It can match incidental text.

Each Rayon worker owns an interpreter and restores prompt snapshots into its existing story buffer. Search distributes parent-command pairs across workers within each breadth layer. Results merge in input order for reproducible shortest routes within the selected action set and exact model. Snapshots include dynamic memory, program counter, frames, output controls and random state. The visited set checks equality after hashing. Parent indices reconstruct a route without copying command histories.

Planning uses seed 1. Replay runs an independent interpreter with the requested seed (default 1). The solver compares memory, frames, program counter and output controls at each prompt, allowing different random streams. Divergence discards the remaining plan and searches from the live snapshot, including its generator. RANDOM 0 resets to the configured seed for reproducibility. A losing terminal outcome cannot be repaired. The planner can miss a route if seed 1 has no solution.

## Limits

- Only line-input V3 stories are supported. Save, restore, character input and quit terminate a branch. Use trusted files because malformed stories or unsupported opcodes may panic in the interpreter.
- Each execution interval allows one million instructions. Search retains up to 50,000 states per plan. Memory usage scales with dynamic memory size times retained states. Exact search distinguishes input buffers and timers, so branching grows quickly.
- `--world` assumes global zero holds the room and the first object's property pointer follows the last V3 object entry. It ignores properties, other globals, stack, timers and RNG. It can discard necessary actions. The randomized test puzzle demonstrates this failure.
- Templates substitute the same dictionary word for every asterisk. Multiword grammar discovery and automatic victory recognition remain open problems.

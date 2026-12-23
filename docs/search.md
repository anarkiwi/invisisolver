# Search and replay

## Prompt keys

The default exact key compares the full VM prompt. `--world` compares room and object entries, plus any explicitly supplied projection. The experimental `--world-globals` key keeps the object entries, all 240 V3 globals and the prompt's non-memory state, including PC, call frames, local variables, stack, RNG and output state. The solver retains the original prompt for execution.

This projection distinguishes switch settings, clocks and local signals. It can merge prompts that differ in arrays or object property data, and changing counters can defeat pruning. Use exact search as a control. This mode has no dependency on Stoneburner.

```sh
target/release/invisisolver target/timed.z3 VICTORY 6 1 --world-globals red blue wait open left right
```

## Shared object goals

The fixtures use the V3 object tree. The solver checks `in=object:parent` against the current direct parent at each prompt. Multiple clauses separated by semicolons must hold at the same time. Names are case insensitive and ambiguous references are rejected. The search treats a change of carrier or a move by a carrier as a new context for novelty. It favors states satisfying more clauses, then states with more requested objects in hand.

```sh
tests/fixtures.sh
target/release/invisisolver target/zork1.z3 'in=leather bag of coins:trophy case' 35 1 --explore --iw1
target/release/invisisolver target/suspended.z3 'in=tres:Central Chamber;quart:Central Chamber' 8 1 --actors --iw1
```

## Suspended

The fixture script downloads [Suspended release 8](https://github.com/historicalsource/suspended) and checks its digest. In this game the status object names a robot. `--actors` uses properties 7 and 9 to distinguish robots from their proxies and property 16 to resolve synonyms. It derives exits from the room of each robot and proposes orders for movement and nearby objects. Its English verb set is limited. The mode does not model the full repair procedure, deadlines or casualty minimization. The shared search and replay code uses no Zork score target for these tasks.

## Zork I

Run `tests/fixtures.sh` to compile the randomized test and fetch release 119 from the [historical source archive](https://github.com/historicalsource/zork1) after building.

```sh
tests/fixtures.sh
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 'The Troll Room' 11 1 --iw --zil --deps
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 Kitchen 4 1 --world
target/release/invisisolver target/zork1.z3 Kitchen 4 1 north south east west 'open window' 'enter window'
```

The archive's .zip file contains raw Z-code. The first search generates commands from the story and seeks the room description. The second searches single dictionary words. The third restricts the command set while retaining exact states. A room description is a partial objective. Use `room=Cellar` to reach the cellar even in darkness, when the player may see only a warning.

## Treasure search

```sh
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 deposit=2 25 123456 --iw1 --zil
cargo test --release --locked autonomous_deposits -- --ignored
```

The goal requires at least N distinct treasures simultaneously inside the trophy case. The solver checks the object tree at each input prompt, including live replay. The inventory report includes nested objects. Only direct children of the case with a positive current treasure value count toward the goal, following [Zork I's scoring routine](https://github.com/historicalsource/zork1/blob/97b7b3d68c075dd9af7da499c3e9690ada3471fd/1actions.zil#L477-L503).

This goal uses Zork I release 119 conventions. The interpreter finds the player and trophy case by name. Candidates come from objects with positive initial TVALUE (property 12). These include damaged variants that can replace other objects, so the number of candidates exceeds the number of simultaneously attainable treasures. The goal counts deposits, including damaged items that still have value. It does not maximize score.

For deposit goals, novelty search keeps separate fact histories for each combination of directly held and deposited treasures, their total value, and whether the player carries an activated object. The grammar supplies the activation attribute from the `turn off` form when available. This approximates portable light. The search defers states where an initially placed treasure loses its parent or all its value. This heuristic can also flag temporary removal. Within each group it prioritizes higher combined value, then more deposits, then shorter paths. It can revisit a known room with a newly acquired item. It can also prune useful detours or miss ways to preserve valuables.

The release test generates a route without supplying commands and independently replays it in a fresh interpreter. It checks the intact egg and painting are directly in the case and verifies the game score.

## Underground exploration

```sh
target/release/invisisolver target/zork1.z3 deposit=3 55 123456 --iw1 --explore
target/release/invisisolver target/zork1.z3 deposit=3 55 1 --iw1 --explore --frotz
```

`--explore` shares the ZIL decoder but limits branching with a set of English verb templates and attributes inferred from grammar hints. It proposes attacks using held weapons, transfers, tool actions and travel. It logs newly reached room numbers so distinct rooms with the same description remain distinguishable. Novelty search distinguishes arrivals with different weapon and light availability. The VM resolves combat, theft and movement restrictions. Search can miss necessary actions and cannot guarantee recovery from a bad live outcome.

## Grammar and action scope

`--zil` decodes seven-byte vocabulary entries and locates the verb pointer table by validating its count-prefixed lists of [fixed or compact syntax records](extraction.md#grammar-and-dispatch). It resolves prepositions, directions and noun operands using the story dictionary. The Zork I layout uses property 18 for synonyms and 5 for room-local objects. The generator searches descendants of the current room and local objects, preferring a unique noun when multiple objects share a name. It uses parser attribute hints for binary actions. Shorter strings come first. Equal-length commands favor matching unary attribute hints and shorter verbs. Explicit commands supplement generated commands.

This mode assumes the packed ZIL layout and property conventions of release 119. Hidden objects can be included. Pseudo-objects, global scenery, adjective disambiguation and actions requiring other synonyms or failing the attribute filter can be missed. The interpreter evaluates each command normally.

## Novelty search

`--iw1` retains a successor when it introduces a fact such as a new room or score, a changed object parent or a flipped attribute relative to the planning root. `--iw2` also retains new pairs of these facts. A move can satisfy the goal even when its state would be pruned. Neither strategy guarantees completeness or shortest paths.

`--iw` tries width one first. If that fails, it restarts at width two with the commands that admitted new states, all recovered directions and the supplied command set. This can combine discoveries such as lighting a lamp and opening a trap door. It can also omit useful commands whose effects were hidden from the first pass. Use `--iw2` to retain the full action generator at width two.

## Replay dependencies

`--deps` instruments live memory accesses from input through the next prompt or termination. A line like `turn=4 reads_from=[2, 3]` identifies earlier turns that last changed a tracked byte read before it was overwritten. The tracker covers object attributes, links, property data and globals except the V3 move clock. Incidental parser and status reads can appear. Stack locals, random choices and control dependencies are outside this analysis. The report does not establish that every listed action is necessary.

## Execution

`prepare.sh` extracts a pinned [encrusted-heart](https://github.com/bkirwi/folly/tree/97f5813086a9adabb70114b12aa5a2073458bc91/encrusted-heart) and applies `vm.patch`. The instruction callback can stop before dispatch. Replay logs READ and RANDOM addresses, breakpoint hits, and status. A text goal matches within a single output interval, including an ending or the opening screen. It can match incidental text.

Each Rayon worker owns an interpreter and restores prompt snapshots into its existing story buffer. Search distributes parent-command pairs across workers at each priority and depth. Results merge in input order. Exact mode uses breadth-first ordering for reproducible shortest routes within the selected action set and model. Snapshots include dynamic memory, program counter, frames, output controls and random state. The visited set checks equality after hashing. Parent indices reconstruct a route without copying command histories.

Planning, worker interpreters and live replay start with the same requested seed (default 1). Snapshot restoration includes the generator state. The solver compares complete prompts including RNG state before reusing a plan. Divergence discards the remaining plan and restarts search at the live snapshot. RANDOM 0 resets to the configured seed. A different sequence of inputs may consume a different number of draws. A losing terminal outcome cannot be repaired.

## Seeded Frotz replay

With `--frotz` both planning and live execution use the supplied seed and the random number sequence of [dfrotz 2.54](https://sources.debian.org/src/frotz/2.54%2Bdfsg-3/src/common/random.c/). Match it with `dfrotz -s SEED`. The same seed in the default generator can yield different combat and theft outcomes. This option only addresses RANDOM behavior. It cannot guarantee compatibility with every interpreter or game.

Run `cargo test --release --locked -- --include-ignored` with `/usr/games/dfrotz` installed to test generated command sequences against an independent interpreter for both fixtures.

## Limits

- Only line-input V3 stories are supported. Save, restore, character input and quit terminate a branch. Use trusted files because malformed stories or unsupported opcodes may panic in the interpreter.
- Each execution interval allows one million instructions. Search defaults to 50,000 states per plan. Set `--states=N` to change this limit. Memory usage scales with dynamic memory size times retained states. Exact search distinguishes input buffers and timers, so branching grows quickly.
- `--world` assumes global zero holds the room and the first object's property pointer follows the last V3 object entry. It ignores properties, other globals, stack, timers and RNG. It can discard necessary actions. The randomized test puzzle demonstrates this failure.
- Templates substitute the same dictionary word for every asterisk. Victory recognition requires a user-supplied goal.

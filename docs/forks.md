# Parallel searches in Planetfall and Zork III

Follow the [build instructions](../README.md). The fixture script verifies pinned copies of [Planetfall release 39](https://github.com/historicalsource/planetfall/tree/7e7af123451789d7d1e59a057e299d6ceed43df8) and [Zork III release 25](https://github.com/historicalsource/zork3/tree/3ec9ed412b5f3cafe65d83c727d07db1fe4a86a8) under the ignored target directory.

## Planetfall

```sh
export RAYON_NUM_THREADS=8
solver=target/release/invisisolver
$solver target/planetfall.z3 'room=Deck Eight' 2 1 --graph --causal --explore
$solver target/planetfall.z3 'in=ID card:player' 1 1 --graph --causal --explore
$solver target/planetfall.z3 'room=Escape Pod' 12 1 --graph --causal --explore --frotz
```

The pickup routine inserts the object referenced by global 82 into literal object 52. An unrelated object has the display name “you”. The exploration generator checks for a unique literal destination in the one-object pickup routines before falling back to name resolution.

Candidate synonym properties must always contain dictionary pointers and must reference at least one flagged noun across the story. The unique field shared by every object with a candidate list supplies the synonyms. Only noun-flagged words enter generated commands. A room-local list must contain the door referenced by each corresponding five-byte directional exit. These constraints select properties 19 and 9 in Planetfall, and 18 and 5 in Zork I. If no unique room-local property is established, local lists are omitted.

The timed door opens after an explosion. Repeated movement attempts and the wait verb can consume different amounts of game time. When the guided single-player search exhausts a nonempty proposal graph, it can retry with the story's zero-object wait verb. The replay test uses seed 1 and checks entry in dfrotz. Enumerating every possible random sequence for the pickup or ascent exceeds the current strong-search limit. Seeded replay makes no guarantee for other seeds.

## Zork III

```sh
export RAYON_NUM_THREADS=8
solver=target/release/invisisolver
$solver target/zork3.z3 'room=Side Room' 11 1 --frotz --graph --symbolic \
  --from=tests/royal.txt --states=100000 \
  n ne e se s sw w nw 'push east wall' 'push south wall' \
  'push west wall' 'push north wall' 'get book' 'put book in slot'
```

The prefix supplies a legal trip from the beginning to the puzzle, including waiting for the cleft. It stops before any wall push. The command list supplies a vocabulary. The only goal is reaching the Side Room. The solver discovers when to move walls, collect the book and pay the fee. The release test replays the prefix and computed route together in dfrotz and checks the fee and exit.

`--from=FILE` takes one command per nonempty line. The VM executes these commands before planning. The depth, reported route and graph facts cover the suffix. Prefix execution resolves any random choices before the search root. Check the starting prompt when changing the prefix, interpreter or seed.

The status room stays the same while moving inside the puzzle. The [puzzle routines](https://github.com/historicalsource/zork3/blob/3ec9ed412b5f3cafe65d83c727d07db1fe4a86a8/3actions.zil#L170-L238) keep the wall layout and location in dynamic memory. Room and object keys alone can lose the solution. The symbolic graph retains memory dependencies observed during VM execution. No maze grid, wall coordinates or puzzle-specific transition rules are encoded in the solver.

## Forking cost

Each worker reuses a Rust interpreter. A fork restores dynamic memory, stacks, control state and RNG from a prompt. The story's static memory stays resident. Plain breadth-first search evaluates every generated command from each distinct snapshot. Symbolic search groups requests under checked guards before expanding them. One local eight-worker run on the book subgoal used 37,145 concrete turns in plain search and 4,563 in symbolic search.

```sh
$solver target/zork3.z3 'in=very ancient book:cretin' 9 1 --frotz --from=tests/royal.txt \
  n ne e se s sw w nw 'push east wall' 'push south wall' \
  'push west wall' 'push north wall' 'get book'
```

The full exit example retained 66,267 prompts and evaluated 115,164 concrete turns plus 812,588 reused outcomes across passes. Its state cap exceeds the default 50,000. Increasing `--states` increases potential memory consumption. The limit counts states, not bytes. Other graph and instruction limits still apply.

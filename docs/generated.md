# Generated V3 planning benchmarks

Build with `./prepare.sh` and `cargo build --release --locked`. Generation requires `inform6` and `z3` on PATH. The independent replay test uses `/usr/games/dfrotz`.

```sh
solver=target/release/invisisolver
"$solver" --generate target/games 1 10 4
"$solver" --generate target/controls 1 10 4 --blocked
"$solver" target/games/1/objects.z3 VICTORY 22 1 --graph --compact
GENERATED_CORPUS=target/games:target/controls cargo test --release --locked --test generated -- --ignored --nocapture
```

Arguments specify the output directory, first seed, number of consecutive seeds and number of switches (1–10). Generation creates one directory per seed and refuses to overwrite it. Set `RAYON_NUM_THREADS` to limit concurrent games and subprocesses. Use a new output directory for a new batch.

## What varies

Each deterministic puzzle has two rooms, a portable key, a fuse and switches. Actions move the player, pick up or drop the key, switch bits in either direction or permanently break the fuse. Each switch's forward action requires a room, its old value, sometimes the key and a random subset of earlier switches in a shuffled dependency order. The last switch and a random subset of the others must reach their targets with the fuse intact. Actions whose guards fail leave the logical state unchanged.

A constructive witness picks up the key and operates switches in dependency order. In a blocked control the only action that can set the last required switch also breaks the fuse. No action repairs it. This invariant makes the goal impossible even beyond the planning horizon.

For each seed the generator writes two Inform 6 sources, two compiled V3 story files and a reference JSON file. The stories use opaque one-word commands with independently shuffled meanings and handler order. The globals layout uses one word per variable. The objects layout uses the location global, the key's parent and attributes on separate objects.

## Reference and checks

The reference contains the initial state vector, conjunctive goal, actions, constructive witness and shortest plan. Facts are pairs of variable index and value. Variable 0 is the room, 1 is the key (room 0, room 1 or held as 2), 2 is the intact fuse and the remaining variables are switch bits. Each action tests all guard facts and simultaneously writes its set facts. Other variables persist. The per-layout vocabulary maps action indices to commands. A null shortest plan denotes an unwinnable control.

* The Z3 SMT solver checks increasing plan lengths over the formal model. The constructive witness bounds positive searches. Controls use the same worst-case horizon of two moves per switch plus two for collecting the key. Disabled actions can be omitted from shortest plans.
* Generation checks the oracle plan in the VM and traverses all reachable nonterminal logical states in breadth-first order. For each state it forks one representative prompt for every dictionary command, compares the decoded successor or victory signal and checks the shortest distance. The emitter and decoder share a storage convention. This check assumes no additional persistent state affects gameplay.
* The corpus test starts a separate graph solver process with just the story path, victory text, fixed horizon and search flags. It compares the resulting length to the reference and replays winning commands in dfrotz. Only a no-policy error passes for a control. The solver uses its existing graph search and has no need for a supplied vocabulary.
* Property tests shrink the seed, switch count and optional action set while preserving the witness. A negative test changes an action's effect after compilation and checks that verification fails.

## Reproduce the initial corpus

```sh
solver=target/release/invisisolver
for n in 1 2 3 4 5; do
    "$solver" --generate target/suite/$n $((200*n)) 200 "$n"
done
"$solver" --generate target/suite/blocked 0 100 4 --blocked
"$solver" --generate target/suite/max 65 1 10
export GENERATED_CORPUS=target/suite/1:target/suite/2:target/suite/3:target/suite/4:target/suite/5:target/suite/blocked:target/suite/max
cargo test --release --locked --test generated -- --ignored --nocapture
```

This benchmark measures compiler conformance and establishes a graph-search baseline. It does not establish learned transition equivalence, generalization to natural-language parsers or robustness to random events during play. For future inference experiments, keep both binaries of a seed in the same data split and withhold sources and references from the learner.

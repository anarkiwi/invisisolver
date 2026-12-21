# Suspended discovery and code layout tests

Use trusted Suspended release 8 after the README build and fixture setup. The shell tests require jq and dfrotz 2.54.

```sh
solver=target/release/invisisolver
"$solver" target/suspended.z3 --discover 1 >target/actions.json
"$solver" target/suspended.z3 --regress 'in=camera:Poet' target/actions.json 1
tests/discover.sh
tests/layout.sh 0 1 42 43 65535
```

## Discovery without a walkthrough

The only inputs to discovery are story bytes and the interpreter seed. The reader assumes Suspended's V3 robot, local object and handler property conventions. It decodes handler control flow and counts distinct objects that compare a global with possible grammar action numbers. The most widely compared global supplies candidate action IDs per object. Grammar templates give commands, supplemented by generic pickup, entry, exit, opening and pushing probes. Grounding uses local nouns, direction properties and carried objects in both argument positions.

Each robot gets a parallel breadth-first exploration from reset. At each prompt, fork a look control and each candidate order. Keep changes to parents and attributes in scope. Expand new locations and new local field values. Carry each acquired item to new destinations with movement and two-object probes. This projection drops combinations of cargo, timers, globals and joint robot state. It can miss necessary actions.

The model records a predecessor per retained transition. Each chain witnesses one way to reach a state. It does not establish causal necessity. For each requested parent assignment the planner selects a shortest observed chain, then schedules the union in a fresh VM. Independently selected chains may conflict. The three test goals check joint movement, joint inventory and retrieval across an obstacle. Discovery has no terminal victory detector.

## Expected failures

Run `cargo test --release --locked xfail` to check three gaps against one shared binary-only model. The completion text currently has no trained terminal rule. The fuse and cutter goals resolve in the story but have no producer for the requested ownership change. The tests check the specific error for each goal. Any other error propagates. A successful plan reports XPASS and fails the test so it can be promoted to independent dfrotz replay.

## Layout fuzzing

```sh
target/release/invisisolver target/suspended.z3 --relocate 42 target/moved.z3 >target/map.json
```

The output path must be new. The seed controls a shuffle of distinct object handlers. The decoder follows direct branches, jumps and fallthrough to bound each routine, including inline strings. Copy each span intact at a word-aligned high-memory address and rewrite all sharing object properties to that packed address. Relative branch distances stay fixed. Direct calls and other references can still reach the original routines. Recompute the V3 length and checksum. The JSON map gives byte offsets and property slots. Output must fit the V3 packed address space. This tests handler placement only. Object IDs, globals, property numbers, grammar tables and most code retain their original layout.

The Rust integration test checks seed reproducibility, changed layouts, property pointers, execution in appended code and graph equality. The shell test repeats discovery for each layout, compares models except for story identity, and compares commands and dfrotz transcripts for each goal. Separately it runs the [demonstration-trained planner](regression.md) on each image and checks the full rank-one transcript against the original. Game RNG stays pinned to 1. Results go under `target/discovery/`. The V3 checksum can collide across layouts, so keep the per-layout models separate.

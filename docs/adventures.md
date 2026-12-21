# The Last Crossing

Use [the ZIL build](zil.md) to exercise the Infocom grammar and dispatch decoder.

A small PunyInform parser adventure for V3 interpreters. A ferry is approaching Gull Rock in fog. Restore the station and guide the ship past the reef.

```sh
./prepare.sh
tests/puny.sh
cargo build --release --locked
target/release/invisisolver --adventures target/islands 0 100
/usr/games/dfrotz -m -p target/islands/0/signal.z3
```

Pass a fresh output directory, first seed and count. Generation needs Inform 6 and [PunyInform 4.7](https://github.com/johanberntsson/PunyInform/tree/7882f8efa98e3a6f7309a2dec1567257b5cff639). The script checks the pinned archive and extracts the library and license under `target/puny`. Include that license when sharing compiled games.

Try standard parser commands such as `look`, `inventory`, `examine shell`, `north` and `ask Mara about ferry`. Movement, synonyms, containers, lighting, scope and implicit actions use the PunyInform library.

## Benchmark design

Each seed produces one seven-room adventure with a common setting and puzzle structure. Five rooms occupy a connected random grid. The cellar and gallery attach by separate stairs. Seeds also change object placement, the keeper's location, the order of the trade and lock puzzles, the safe channel and the number of turns available to signal. Randomness occurs during generation. Play is deterministic.

Keep only `signal.z3` visible to a solver. The victory text is `You have won`. The source, `reference.json` and `win.txt` contain spoilers. Replay a witness with

```sh
case_dir=target/islands/0
{ cat "$case_dir/win.txt"; echo quit; } | /usr/games/dfrotz -m -p "$case_dir/signal.z3"
```

## Reference model and limits

The generator places the key and locket only at sources that are already reachable. Each placed tool makes another source available for a subsequent item. The foghorn window allows at least the shortest walk from the Horn House to the gallery plus one signal command. A missed window can be reopened. Choosing the wrong channel while the signal is ready ends the game.

The generator uses breadth-first search on a restricted action model to produce a witness. At the last prompt it forks the Rust VM to check both the winning and losing signals. The release test replays solutions, wrong signals and delays in dfrotz. A witness demonstrates solvability. It does not establish an optimal command count for the full parser or demonstrate that the binary-only solver can infer the puzzle.

The JSON lists variable names, indexed room names and exits, initial values, goal, actions and witness. Guards and effects use pairs of variable index and value. Inventory values 0, 1 and 2 represent uncollected, held and used respectively. The timer counts down after a modeled turn if it was positive at the start. The reference planner skips unchanged actions, including waits. Its vocabulary omits losing commands, reversals and most parser interactions. The existing Infocom grammar extractor does not decode PunyInform grammar tables.

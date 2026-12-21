# invisisolver

Parallel search and adaptive replay for trusted V3 Z-machine stories. Planning and replay share a seed (default 1). Saved plans supply their seed unless explicitly overridden. Requires stable Rust and Git. Tests also use Inform 6, Mono, unzip, the Z3 SMT solver, curl and sha256sum. Full release tests use dfrotz 2.54.

```sh
./prepare.sh
cargo build --release --locked
tests/fixtures.sh
cargo test --locked
target/release/invisisolver target/puzzle.z3 VICTORY 2 123456
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 deposit=3 55 1 --iw1 --explore --frotz
target/release/invisisolver target/suspended.z3 'in=tres:Poet;quart:Sensa' 6 1 --iw1 --actors
```

```text
invisisolver STORY --navigate GOAL COMMAND_FILE [SEED]
invisisolver STORY --order GOAL COMMAND_FILE [SEED]
invisisolver STORY --discover [SEED]
invisisolver STORY --relocate LAYOUT_SEED NEW_STORY
invisisolver STORY --learn-actions GOAL COMMAND_FILE [SEED]
invisisolver STORY --regress GOAL MODEL_JSON [SEED]
invisisolver STORY --select=POOL GOAL COMMAND_FILE [SEED]
invisisolver STORY --execute GOAL PLAN_JSON [SEED]
invisisolver STORY --fuzz GOAL COMMAND_FILE [SEED]
invisisolver STORY --oracle GOAL COMMAND_FILE [SEED]
invisisolver STORY --refine=PROBE GOAL COMMAND_FILE [SEED]
invisisolver STORY --infer ENDING
invisisolver --adventures DIR SEED COUNT [--zil]
invisisolver --generate DIR SEED COUNT SWITCHES [--blocked]
invisisolver STORY --victory ENDING [STATE_BUDGET]
invisisolver STORY --analyze [--from=FILE] [--seeds=1,2,...] [--frotz] [COMMAND ...]
invisisolver STORY GOAL DEPTH [SEED [--world[=FILE]|--iw|--iw1|--iw2|--graph|--strong] [--compact|--symbolic|--causal] [--states=N] [--from=FILE] [--facts=FILE] [--zil|--explore|--actors] [--deps] [--frotz] [COMMAND ...]]
```

- [Reconstruct Suspended navigation](docs/navigation.md) with `--navigate` and verify a compressed schedule.
- [Plan a new action order](docs/ordering.md) with `--order` from measured object transitions.
- [Discover Suspended actions and fuzz code layouts](docs/discovery.md) with `--discover` and `--relocate`.
- [Learn action rules and solve from a fresh game](docs/regression.md) with `--learn-actions` and `--regress`.
- [Select actions and adapt a plan across seeds](docs/selection.md) with `--select` and `--execute`.
- [Fuzz a winning schedule](docs/fuzz.md) with `--fuzz` to recover state transitions and test outcome explanations.
- [Probe walkthrough graphs and infer ZIL transition models](docs/inference.md) with `--oracle` and `--infer`.
- Generate [playable lighthouse adventures](docs/adventures.md) with `--adventures target/islands 0 10 --zil` after `tests/zilf.sh`. See [native ZIL benchmarks](docs/zil.md).
- Generate [paired V3 puzzles and reference models](docs/generated.md) with `--generate target/games 1 10 4`.
- Trace [Zork I victory conditions](docs/victory.md) and search from a fresh game with `--victory "Inside the Barrow" 50000`. Check `search.won` for completion.
- Use an output substring, an exact status room such as `room=Kitchen`, or a hexadecimal instruction address such as `@5ae0`.
- Use `deposit=N` to collect and place N treasures in the Zork I trophy case. See [treasure search](docs/search.md#treasure-search) for assumptions.
- Combine ownership, activation and location in `state=carry(lamp);on(lamp);at(Menhir Room)`. See [Zork II and object effects](docs/objects.md).
- Use `in=object:parent` for a direct containment goal. Join simultaneous goals with `;` and quote the whole argument.
- Without a generator or commands the solver tries individual ASCII dictionary entries. Quote commands and templates such as `'open *'`.
- Use `--zil` for a compatible Infocom grammar, `--explore` for focused Zork I exploration or `--actors` for Suspended robot orders.
- Use `--frotz` to plan and replay with the supplied dfrotz seed.
- Learn [room-specific memory keys](docs/refinement.md) with `--refine=look` and load them into search with `--world=FILE`.
- Use `--iw` for two passes of novelty search or `--world` to merge states by room and object table. Both can miss solutions.
- Use `--analyze` for a JSON grammar and dispatch report. Add `--compact` to graph searches to merge states and commands by their effects. See [state machine extraction](docs/extraction.md).
- Use `--causal` with `--graph` or `--strong` to [plan backward from room, containment and deposit goals](docs/causal.md). It includes `--symbolic`.
- Use `--symbolic` with either graph mode to share turns across prompts under [checked input conditions](docs/symbolic.md). It includes `--compact`.
- Use `--graph` for seeded graph search or `--strong` for a strategy covering every modeled random outcome. See [execution facts and policies](docs/graph.md).
- Use `--deps` to report data dependencies between replay turns.
- Use `--from=FILE` to replay a command prefix before search. See [Planetfall and the Royal Puzzle](docs/forks.md) for timed gates, parallel search and `--states=N`.
- Set `RAYON_NUM_THREADS` to choose the CPU worker count.

See [search and replay](docs/search.md) for examples, instrumentation and limits.

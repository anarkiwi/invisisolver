# invisisolver

Rust solver for trusted V3 Z-machine stories. It forks an instrumented interpreter, learns object transitions and checks plans by replay. The main benchmark is Infocom’s *Suspended*.

| Starting information | Verified result |
| --- | --- |
| Suspended binary and containment goals | Joint robot movement in 2 inputs, joint inventory in 6, camera retrieval in 21 |
| Suspended binary and a winning demonstration | A different 57-input rank-one solution at RNG seed 1 |
| Zork I binary and victory text | Partial route with six treasures deposited |

**Autonomous full-game victory remains open.** The binary-only learner assumes Suspended’s object conventions. Its strict expected-failure tests cover victory, Iris acquiring the fuse and Sensa acquiring the cutter. An unexpected success or a different failure fails the test.

## Run

Use Linux with stable Rust, Git, curl, a C compiler for bundled SQLite and Inform 6. Cargo runs `prepare.sh` for the pinned interpreter. Fixtures download into ignored storage. Full tests also require Z3 and dfrotz 2.54. The experiment scripts use Bash, Perl and jq.

```sh
./prepare.sh
tests/fixtures.sh
cargo build --release --locked
solver=target/release/invisisolver
"$solver" target/suspended.z3 --discover 1 >target/model.json
"$solver" target/suspended.z3 --regress 'in=camera:Poet' target/model.json 1
```

Set `RAYON_NUM_THREADS` to control CPU parallelism. Keep the same game seed for discovery, planning and replay.

## Verify

```sh
cargo test --release --locked -- --include-ignored
tests/discover.sh
tests/regress.sh
tests/layout.sh 42 43
tests/fuzz.sh
```

- [Infocom fixtures and solver gap inventory](docs/infocom.md)
- [Stoneburner scheduling, replay evidence and confirmation](docs/stoneburner.md)
- [Paired solver studies and peer review](docs/peers.md)
- [Debugger, disassembly, parallel probes, slicing and benchmarks](docs/tools.md)
- [Dependency queries, map, timers and call targets](docs/dependencies.md)
- [Discovery and layout tests](docs/discovery.md) · [Action learning](docs/regression.md) · [Schedule fuzzing](docs/fuzz.md)
- [Play a game from a script](docs/scripts.md) · [Declared goals and verdicts](docs/goals.md) · [Search and replay](docs/search.md) · [Zork I victory analysis](docs/victory.md) · [Walkthrough probes across five games](docs/inference.md)
- [CLI reference and further experiments](docs/cli.md)

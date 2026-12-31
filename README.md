# invisisolver

A Rust solver for Z-machine stories of versions 3 to 5. [dezorkify](https://github.com/anarkiwi/dezorkify) is its interpreter.

- [Full-game planning](docs/solve.md) uses hand-authored objectives and puzzle methods, recovered ZIL IR and live VM search across nine story releases.
- [Destination routing](docs/navigation.md) finds and verifies routes to rooms, actors and objects.
- [Experimental planning](docs/zil.md) derives candidate commands from dezorkify ZIL IR and checks their effects in the VM.
- [Z3 reachability](docs/offline.md) checks bounded V3 executions against an ending predicate using instruction-level IR.
- [V3 model audit](docs/audit.md) checks predicted effects against VM execution.
- [Hand solution oracles](docs/oracle.md) check milestone dependencies and endings on fresh VM runs.
- [Dependency comparison](docs/dependencies.md) checks evidence from recovered IR against hand solutions.
- [Search](docs/search.md): bounded breadth-first search over literal commands, with a choice of state key.
- [Goals](docs/goals.md): declared goals in a JSON file, judged by replaying commands from a fresh start.
- [Scripts](docs/scripts.md): Rhai scripts that play each story of the [catalog](docs/infocom.md) up to V5 to its ending, on any seed.
- [Stoneburner](docs/stoneburner.md): paired evaluation of search policies and solver builds.

## Build

Use Linux with stable Rust and network access for the dezorkify Git dependency. The fixtures need Inform 6 and curl, and download into ignored storage.

```sh
cargo build --release --locked
tests/fixtures.sh
```

## Run

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 Kitchen 4 1 north east 'open window' west
"$solver" target/zork1.z3 goals=tests/goals/mailbox.json 4 1 'open mailbox' 'get leaflet' 'close mailbox'
"$solver" target/zork1.z3 --play tests/scripts/zork1.rhai --seeds=1-5
```

Set `RAYON_NUM_THREADS` to choose the number of worker threads. See the [command reference](docs/cli.md).

## Verify

```sh
cargo test --release --locked -- --include-ignored
python -m pip install -r requirements-dev.txt
pytest -n auto --dist=worksteal --ignore=tools/test_scripts.py
fixturecache fetch tests/infocom.toml
RAYON_NUM_THREADS=1 pytest -n auto --dist=worksteal tools/test_scripts.py
```

CI runs the same checks in Docker, one build target each: `rust-test`, `test` and `playback`.

## Documentation

- [Command reference](docs/cli.md)
- [Enumerate parser commands](docs/parser.md)
- [Search and state keys](docs/search.md)
- [Declared goals and verdicts](docs/goals.md)
- [Scripts](docs/scripts.md)
- [Measure full-game progress across search budgets](docs/progress.md)
- [Generic solver campaign](docs/campaign.md)
- [Stoneburner evaluation](docs/stoneburner.md)
- [Infocom catalog and fixtures](docs/infocom.md)
- [Survey of the catalog](docs/survey.md)
- [Shapes the compiler and library leave](docs/premise.md)
- [Prior research](docs/research.md)

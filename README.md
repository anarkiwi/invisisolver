# invisisolver

Parallel search and adaptive replay for trusted V3 Z-machine stories. Requires stable Rust and Git. Tests also use Inform 6, curl and sha256sum.

```sh
./prepare.sh
cargo build --release --locked
tests/fixtures.sh
cargo test --locked
target/release/invisisolver target/puzzle.z3 VICTORY 2 123456
RAYON_NUM_THREADS=8 target/release/invisisolver target/zork1.z3 deposit=2 25 1 --iw1 --zil
```

```text
invisisolver STORY GOAL DEPTH [LIVE_SEED [--world|--iw|--iw1|--iw2] [--zil] [--deps] [COMMAND ...]]
```

- Use an output substring, an exact status room such as `room=Kitchen`, or a hexadecimal instruction address such as `@5ae0`.
- Use `deposit=N` to collect and place N treasures in the Zork I trophy case. See [treasure search](docs/search.md#treasure-search) for assumptions.
- Omit commands to try ASCII dictionary entries. Quote commands and templates such as `'open *'`.
- Use `--zil` to generate scoped commands from a compatible Infocom grammar.
- Use `--iw` for two passes of novelty search or `--world` to merge states by room and object table. Both can miss solutions.
- Use `--deps` to report data dependencies between replay turns.
- Set `RAYON_NUM_THREADS` to choose the CPU worker count.

See [search and replay](docs/search.md) for examples, instrumentation and limits.

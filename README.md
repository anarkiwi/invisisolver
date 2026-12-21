# invisisolver

Parallel breadth-first search and replay for trusted V3 Z-machine stories.
Requires stable Rust, Git, and Inform 6 for the test fixture.

```sh
./prepare.sh
cargo build --release --locked
inform6 -v3 tests/puzzle.inf target/puzzle.z3
cargo test --locked
target/release/invisisolver target/puzzle.z3 VICTORY 2 123456
```

```text
invisisolver STORY GOAL DEPTH [LIVE_SEED [--world] [COMMAND ...]]
```

- Supply a case-sensitive output substring or an instruction address such as `@5ae0` in hexadecimal.
- Omit commands to try individual ASCII dictionary entries. Quote multiword commands and templates such as `'open *'`.
- Set `RAYON_NUM_THREADS` to choose the CPU worker count.
- Use `--world` for faster, incomplete exploration by room and object table.

See [search and replay](docs/search.md) for Zork I, instrumentation and limits.

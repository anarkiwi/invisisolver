# invisisolver

Experimental V3 interactive fiction planner using [dezorkify](https://github.com/anarkiwi/dezorkify) IR and a Z-machine interpreter.

- [Transition extraction and replay audit](docs/transitions.md)
- [Backward score analysis and bounded Z3 planning](docs/planning.md)

Build with stable Rust. Install Z3 for planning and Inform 6 for tests. Run `cargo test --locked` or `docker build --target test .`. The two ignored recovery tests require a configured dezorkify MLIR environment.

Keep local stories, IR, reference inputs and generated reports under the ignored `out/` directory.

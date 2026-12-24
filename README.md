# invisisolver

Rust solver and analysis tools for trusted V3 Z-machine stories. The solver forks an instrumented interpreter, learns object transitions and checks plans by replay.

| Task | Inputs | Verified result |
|---|---|---|
| [Static room maps](docs/room-map.md) | Five V3 stories | 492 of 533 distinct directed pairs on seed 1 winning replays |
| [Generic output search](docs/story-win.md) | V3 story and target text | Four seed-1 wins at maximum result in dfrotz |
| [Release-specific wins](docs/story-win.md#release-specific-reference-strategies) | Planetfall, Zork I, Zork III or Suspended story | 80/80, 350/350, 7/7 and rank 1 in dfrotz |
| [Joint state planning](docs/story-plan.md) | V3 story and state predicates | Lit lamp and garlic in Zork I, lit lamp in Zork III |
| [Discovery](docs/discovery.md) | Suspended story and containment goals | Joint movement in 2 inputs, joint inventory in 6, camera retrieval in 21 |
| [Ending search](docs/victory.md) | Zork I story and victory text | Partial route with six treasures deposited |
| [Story-only Planetfall experiment](docs/planetfall.md#story-only-experiment) | Release 37 and victory output PC | 80/80 and promotion in dfrotz |
| [Planetfall solver](docs/planetfall.md) | Release 37, walkthrough and seed | 80/80 and promotion in dfrotz |
| [Suspended and Zork solvers](docs/guided.md) | Pinned releases, walkthroughs and seed | Rank 1, 350/350, 400/400 and 7/7 in dfrotz |
| [Assisted planning](docs/ir-panel.md) | Stories, demonstration-derived operators and hand-selected IR | Zork I 350/350, Planetfall 80/80, Suspended rank 1 on four seeds |

Generic output search selects planning rules from story code. The reference solvers select strategies by release. The assisted models retain puzzle actions, timing and ordering information.

## Build and run

Use Linux, stable Rust, Git, curl, a C compiler for bundled SQLite and Inform 6. Run from the repository root. Keep downloaded fixtures, traces and study outputs in ignored storage.

```sh
umask 077
./prepare.sh
tests/fixtures.sh
cargo build --release --locked
export RAYON_NUM_THREADS=2
solver=target/release/invisisolver
"$solver" target/suspended.z3 --discover 1 >target/model.json
"$solver" target/suspended.z3 --regress 'in=camera:Poet' target/model.json 1
```

## Verify

Full fixture tests also use Z3 and dfrotz 2.54. The experiment scripts use Bash, Perl and jq. For Python tools follow the [environment setup](docs/stoneburner.md).

```sh
cargo test --release --locked -- --include-ignored
```

[Documentation index](docs/README.md) · [CLI](docs/cli.md) · [Reproduce assisted wins](docs/ir-panel.md) · [Compare policies](docs/stoneburner.md)

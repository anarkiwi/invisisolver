# Native ZIL benchmarks

Use this generator to test a solver that reads Infocom V3 tables, follows indirect calls and reasons about state changes. The [PunyInform version](adventures.md) provides a separate parser implementation of the same scenario.

## Build and analyze

Install Mono, unzip and curl. The fixture script verifies the [ZILF 0.8 archive](https://www.ifarchive.org/if-archive/infocom/compilers/zilf/) and installs it inside the ignored target directory. The compiler and ZAPF assembler run under Mono.

```sh
./prepare.sh
tests/zilf.sh
cargo build --locked --release
solver=target/release/invisisolver
RAYON_NUM_THREADS=4 "$solver" --adventures target/native 0 32 --zil
"$solver" target/native/0/signal.z3 --analyze look inventory north >target/native-profile.json
"$solver" target/native/0/property.z3 room=Workshop 1 1 --zil
/usr/games/dfrotz -m -p target/native/0/attribute.z3 <target/native/0/win.txt
```

Each seed produces three stories with the same world and witness commands. The log contains a clue. The game tests whether the player has read it before allowing the final signal.

| Story | Knowledge represented by | Write | Read |
|---|---|---|---|
| signal.z3 | Global variable | store | global operand |
| attribute.z3 | Journal attribute | set_attr | test_attr |
| property.z3 | Journal property | put_prop | get_prop |

Give the solver only a story file. Keep all variants of a seed together in evaluation splits. The generated ZIL, assembly, reference model and command sequence give away the answers. The corresponding JSON profiles contain execution evidence for the witness, including global changes as zero-based index, old value and new value, plus object deltas on turns returning to an input prompt. The global changes include parser workspace.

## Structural comparison

The following counts come from the binary analyzer for seed 0 and the pinned Zork I release 119 fixture.

| Feature | Generated ZIL | Zork I |
|---|---:|---:|
| Vocabulary entry bytes | 7 | 7 |
| Dictionary entries | 188 | 684 |
| Verb codes | 59 | 135 |
| Grammar rows | 84 | 267 |
| Action slots | 61 | 148 |
| Objects including library objects | 29 | 250 |

Both use eight-byte syntax records, dictionary word classes, packed routine addresses and indirect action and preaction calls. The ZILF library has its own parser and different table placement. The decoder checks both layouts. Zork I places syntax lists between the verb pointer table and the action table. ZILF places them after the action and preaction tables. Object property numbers can also change across builds.

The generated story exercises object handlers, a room handler, conditional exits, containment, object flags, a global clock queue and an interrupt routine that expires the signal window. The compiler generates the parser and dispatch code. No custom single-word input loop is used.

The generator validates winning and losing signals by forking the last prompt. The release test checks both table extraction and dispatch, a generated movement command, different storage effects and timeout behavior. The reference route comes from a restricted model with privileged information. These fixtures do not establish binary-only solution of the whole game, or reproduce Infocom's exact compiler, combat or NPC scheduling.

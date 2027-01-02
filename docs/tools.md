# Tools

Two toolchains do the Z-machine work, so a solver does not implement a decoder, an interpreter
or a decompiler:

| Tool | Gives |
| --- | --- |
| [dezorkify][dz] | story decoding, disassembly and a batch virtual machine with snapshots |
| [Deity Informant][di] ([zcode][dizc], [zil][dizil]) | recovered, editable ZIL that rebuilds to the original bytes |

Both need Linux and Python 3.12 or later.

## dezorkify

```sh
python -m pip install dezorkify
```

### Command line

| Command | Use |
| --- | --- |
| `dezorkify info STORY [--json]` | header, memory map, objects with attributes and properties, dictionary, abbreviations |
| `dezorkify disasm STORY [--json \| --dot]` | every routine, found from the entry point and by sweep |
| `dezorkify audit STORY` | what each byte of the file is, and what does not fit |
| `dezorkify run STORY --inputs=FILE` | play a story, one line of the file per prompt |
| `dezorkify run STORY --inputs=FILE --diff` | one JSON line per move: text, stop reason and the dynamic memory bytes that changed |
| `dezorkify repeat STORY --line=TEXT` | repeat a line until the state recurs or the story ends |
| `dezorkify explore STORY` | force untaken branch sides by changing memory, and list what is still unreached |

`info --json` has `map` (addresses of `globals`, `objects`, `dictionary`, `static`, `high`,
`abbreviations`), `objects` and `dictionary`. `run --diff` is the quickest way to see which
addresses a command touches.

### Python

The [Python package][dzpy] runs whole batches of turns in Rust on all threads and returns
NumPy columns. This is the interface a search should use.

```python
import dezorkify as dz

program = dz.Program.open("story.z3")
start = program.start(seeds=[1]).states          # one state per seed, at the first prompt
turns = start.run(["open mailbox", "look"])      # every line in every state
print(turns.text(0), turns.stop[0] == dz.Stop.LINE)
new = turns.states.unique(dz.Mask(random=True))  # rows whose state differs
row, first, last = turns.changes()               # changed byte ranges per row
```

| Object | Use |
| --- | --- |
| `Program` | `info()`, `disasm()`, `dictionary`, `version`, `sha256`, `start()` |
| `States` | immutable snapshots that share equal pages: index, slice, concatenate, `run`, `hash`, `unique`, `same`, `words`, `bytes`, `globals`, `objects(i)`, `poke`, `score` |
| `Turns` | one row per job: `states`, `parent`, `line`, `stop`, `steps`, `draws`, `text(i)`, `changes()` |
| `Mask` | address ranges, and optionally the random generator, that a comparison ignores |
| `Seen` | the set of states a search has met; `add` says which are new |
| `Goal` | stop a job when a word takes a value, a range changes or a routine address is reached |
| `Coverage` | the instructions that batches have run |

Points that matter for a solver:

- **Randomness is an input.** `start(seeds=...)` and `run(seeds=..., draws=...)` fix the
  generator or dictate the next draws.
- **Timed input is an input.** `run(timeout=True)` delivers the timer in place of a line.
- **A refused input does not fail the batch.** The job gets `Stop.REFUSED` and its parent's
  state.
- **Masks come from probing.** Lines that do nothing still change memory (move counters, the
  input buffer). Their changed ranges make the mask for comparing states.

The [Python guide][dzpy] has a complete breadth-first search to the first score change. The
[virtual machine specification][dzvm] covers the Rust API, move diffs and exploration.

## Deity Informant

`deity-informant-zcode` turns a story into a layout program: every routine, instruction and
data extent with its address. `deity-informant-zil` turns that into ZIL and compiles it back.
The emitter needs `mlir-opt` from LLVM 22 and the `irbridge-read` reader, so run it from the
image that the `deity-informant-zil` Dockerfile builds:

```sh
git clone https://github.com/anarkiwi/deity-informant-zil
docker build --target test -t di-zil deity-informant-zil
```

One story, inside that image:

```sh
python -m deity_informant_zcode.layout_ir story.z5 program.json
deity-informant-zil --layout program.json recovered.zil
deity-zil-build recovered.zil rebuilt.z5
cmp story.z5 rebuilt.z5
```

A directory of stories:

```sh
python -m deity_informant_zcode.survey inputs layouts.csv --layout-dir layouts --jobs 12
python /src/tools/corpus.py layouts results --jobs 12
```

`survey` writes one layout per story and a status row in `layouts.csv`. `corpus.py` writes
`NAME.zil` and the rebuilt story for each layout, `report.csv` (`identical`, `different` or
`failed`, with the first differing operation) and `explicit.json`.

### Reading recovered ZIL

The [dialect][roundtrip] is compact ZIL with placement comments. Names are not recovered, so
symbols are numbers with a prefix:

| Symbol | Meaning |
| --- | --- |
| `Rn` | routine at byte address n |
| `Ln`, `Gn` | local n, global n, both from 0 |
| `An`, `Pn` | attribute n, property n |
| `,NAME` | object, named from its short name |
| `DATA-n` | byte table of initial memory at address n |
| `Bn` | label at byte address n |

Control flow is recovered as `COND`, `AND`, `OR`, `REPEAT`, `PROG`, `AGAIN` and `RETURN`.
Objects are declared with `DESC`, `IN`, `FLAGS` and raw property bytes. A comment starting with
`@` after a form is a placement record that the bundled compiler needs to reproduce the
original bytes. Keep it attached to its form when editing.

Not recovered, and left as bytes in `DATA-n` tables or property values: the dictionary, syntax
and grammar tables, exit properties, the clock table and the meaning of each global. The
[game model](game-model.md) says what to look for. `dezorkify info` decodes the dictionary
words and the objects. Neither tool decodes syntax or grammar tables, exits or the clock table.

## Local corpus

Story files are copyrighted. They and everything derived from them stay in an untracked `out/`
directory and are never committed.

```sh
git clone --branch v0.4.0 https://github.com/anarkiwi/dezorkify
deity-informant-zil/tools/fixtures.sh dezorkify out
```

`fixtures.sh` fetches the pinned Infocom stories with their original sources and the pinned
[IF Archive][ifarchive] stories, verified by checksum, into `out/corpus` and `out/inputs`.
Further releases of the Infocom games are in the [Infocom Catalog][catalog].

## References

- [dezorkify][dz]: [decoder](https://github.com/anarkiwi/dezorkify/blob/main/docs/decoder.md),
  [virtual machine][dzvm], [Python][dzpy]
- [deity-informant-zil][dizil]: [dialects and validation][roundtrip],
  [lift analyses](https://github.com/anarkiwi/deity-informant-zil/blob/main/docs/lift.md)
- [deity-informant-zcode][dizc]:
  [layout](https://github.com/anarkiwi/deity-informant-zcode/blob/main/docs/layout.md),
  [provider](https://github.com/anarkiwi/deity-informant-zcode/blob/main/docs/provider.md)
- [Deity Informant][di] and its [IR](https://github.com/anarkiwi/deity-informant-ir)

[dz]: https://github.com/anarkiwi/dezorkify
[dzpy]: https://github.com/anarkiwi/dezorkify/blob/main/docs/python.md
[dzvm]: https://github.com/anarkiwi/dezorkify/blob/main/docs/vm.md
[di]: https://github.com/anarkiwi/deity-informant
[dizc]: https://github.com/anarkiwi/deity-informant-zcode
[dizil]: https://github.com/anarkiwi/deity-informant-zil
[roundtrip]: https://github.com/anarkiwi/deity-informant-zil/blob/main/docs/roundtrip.md
[ifarchive]: https://www.ifarchive.org/indexes/if-archive/games/zcode/
[catalog]: https://eblong.com/infocom/

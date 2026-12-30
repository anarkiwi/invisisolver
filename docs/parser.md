# Enumerate parser commands

`--parser` discovers commands at one prompt using the story's parser. It needs no
goal, solution, command list or interpretation of the game's prose. Keep reports
private. They contain story vocabulary.

```sh
solver=target/release/invisisolver
Z_PLUGIN=/path/to/z.so "$solver" target/zork1.z3 --parser > opening.json
jq '.bindings[] | select(.binding.indirect != 0)' opening.json
```

Use a matching dezorkify MLIR plugin and runtime for recovery. To reuse an
existing ZIL IR file, supply `--ir=FILE`. The solver checks the story SHA-256,
Z-machine version and schema (1.4 or newer within major version 1). It requires
a unique dispatcher, action and object globals and a recovered handler call site.

```sh
"$solver" story.z3 --parser --ir=story.json --pairs=profiles > fast.json
"$solver" story.z3 --parser --ir=story.json --pairs=all > full.json
jq -s 'map([.bindings[].binding]) | .[1] - .[0]' fast.json full.json
```

## Choose the prompt

The default seed is 1. Set `--seed=N` to reproduce another run. At startup the
solver sends Enter once per distinct key input address until a line prompt.
`startup_enters` counts these inputs. A repeated key request needs an explicit
prefix. A story can also ask a setup question in line mode. Zero dispatches
may indicate a setup prompt.

Use `--from=FILE` to replay a prefix from startup, one input per line. At a key
prompt use a single printable key or a [key name](scripts.md) such as `enter`
or `space`. An empty line gives Enter. Including a prefix disables automatic
key input when the prefix has at least one line. Every probe restores the same
snapshot, including the random generator and parser history.

## Choose the input space

1. Try single dictionary words, including direction abbreviations. Omit command
   separators, quotes, whitespace and control characters.
2. Try every recovered single-object template with each candidate noun phrase.
   These include dictionary nouns and adjective-noun pairs inferred from shared
   object property numbers, dictionary addresses and older adjective codes.
3. Try ordered pairs of phrases, including repeated phrases, for recovered
   two-object templates. Select the phrases with `--pairs`.

| Mode | Phrases used in both slots |
| --- | --- |
| `none` | Skip the pair scan |
| `active` (default) | All phrases producing a nonzero direct or indirect argument in a single-object probe |
| `profiles` | One shortest active phrase per distinct sequence of dictionary role flags and single-object dispatch observations |
| `all` | All candidate phrases, including those with no single-object dispatch |

The default takes a shortest spelling for each verb and preposition alias list
in templates. Add `--aliases` for every recovered spelling. Set
`RAYON_NUM_THREADS` to control parallelism. Each binary template costs the
square of `pair_phrases` probes. Both shortcuts can miss bindings. Compare
against `all` at the same prompt and seed before relying on them.

Even `--pairs=all --aliases` covers a finite grammar. Property inference can
miss vocabulary. There is no general enumeration of free text, numbers, actor
addresses, lists, chained commands or replies to clarification questions.

## Read the report

Each `bindings` row records the shortest input found (lexical tie break), the
number of matching probes and a `binding`. After entry to the dispatcher, the
observer stops at the first recovered call site with a known handler source.
`stage` is that instruction address. `actor` is null if the actor global is
ambiguous. The remaining fields hold raw global values. For example a direction
code can occupy the direct object slot.

A dispatch shows how the parser bound an input. The action can still fail.
Two inputs with equal bindings may have different effects. Replay witnesses
from the same prompt to measure state changes before using them in a planner.

`phases` gives counts for each sweep. A return to line input before the
observed call site is `intercepted` if the dispatcher ran and `line` otherwise.
Either may include further questions. Other outcomes are `dispatch`, `key`,
`quit`, `too_long`, `fault` and `budget`. Inspect faults and instruction
budget exhaustion before interpreting missing bindings. Rates go to stderr.

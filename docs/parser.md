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

## Request a binding

Pass `--bind=ACTOR:ACTION:DIRECT:INDIRECT` to try spellings of one binding at a single prompt. The four fields are decimal values from the matching story release. Use zero for absent arguments. Actor zero requests ordinary commands with no actor check. A nonzero actor requests both ordinary and addressed commands and requires that actor at dispatch. This needs a unique actor global.

```sh
set -eu
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --parser --ir=target/zork1.json \
    --bind=44:46:230:0 >target/open.json
jq '[.attempts[] | select(.matched) | {input,dispatches,changes}] | first' target/open.json
```

The inverse index joins the action to recovered syntax and looks up only the requested argument IDs. It uses noun synonyms, adjective combinations and verb and preposition aliases. A unary handler that reads exits supplies movement syntax. Its direct argument indexes direction codes separately from object IDs. The index also includes bare directions. Omit `--aliases` and `--pairs` in this mode.

Each candidate starts from the same snapshot, including parser history. The VM continues through dispatch to the next prompt, termination or instruction limit. Each dispatcher entry arms observation of the first known handler call site. An addressed command can select an actor and then dispatch a second action. A match anywhere in the sequence sets `matched`. Candidates appear in length and lexical order, including failed spellings. The report counts both candidates and matches. A successful query can find zero matches.

The `changes` object contains net parent changes in `moves`, attribute changes as `[object,[bit,set]]` in `flags` and new signed values by zero-based slot in `globals`. It is null for a fault, an instruction limit or an overlong line. Parser state, implicit actions and end-of-turn events can all change memory. Verify the desired effect separately from a matching dispatch.

## Observe a destination search

With recovered IR and usable dispatch metadata, [destination routing](navigation.md) records `search.parser` during the existing VM probes. This includes abandoned branches and excludes startup and final replay. Missing dispatch metadata disables the observation. The planner keeps its search order and probe budget.

| Fields | Meaning |
| --- | --- |
| `turns`, `dispatched`, `multiple` | Commands executed, commands with a dispatch and commands with more than one dispatch |
| `intercepted` | Returns to line input after dispatcher entry without an observed handler |
| `grammar_actions`, `observed_actions` | Distinct actions with indexed syntax and how many of them appeared at dispatch |
| `bindings` | Distinct observed actor, action and argument tuples across all stages |
| `modeled`, `ambiguous` | Commands with one or more possible grammar bindings and those with multiple possibilities |
| `matched`, `mismatched` | Modeled commands with a compatible dispatch and those with only incompatible dispatches |
| `undispatched`, `unverifiable` | Modeled commands with no dispatch or with a required actor that cannot be checked |
| `moved`, `flags_changed`, `globals_changed` | Turns changing at least one parent, attribute or global respectively |
| `unresolved` | Counts by command and reason, including unmodeled commands, with candidate `requests` for `--bind` |

A match means that at least one grammatical interpretation agrees with a dispatch. A planned route additionally checks the intended actor. Ambiguous names can still select an unintended object. Navigation independently verifies movement and gate effects.

Set `INVISISOLVER_TRACE=1` for private per-turn records of grammar candidates, dispatches and changes. To investigate an unresolved command, use its preceding path as the prefix file and the same seed. Pass a value from `requests` to `--bind`. The inverse probes run only on this explicit request. Failure at one prompt does not rule out a spelling after a change of location, inventory or parser history.

### Development measurement

Using the [destination comparison](navigation.md#development-comparison) protocol, the 18 paired runs reproduced the reference search and replay measurements with the observer enabled. At 10,000 probes per run the three seeds gave the following counts, in order.

| Story | Compatible dispatch | Incompatible dispatch | No observed dispatch |
| --- | --- | --- | --- |
| Zork I | 9,956 / 9,903 / 9,886 | 0 / 0 / 0 | 44 / 97 / 114 |
| Suspended | 4,941 / 4,941 / 4,941 | 5,059 / 5,059 / 5,059 | 0 / 0 / 0 |

Every incompatible turn in Suspended came from the attempt to acquire the fuse. At the first such prompt on seed 1, after 23 inputs, the two candidate actor IDs yielded the same 1,152 distinct spellings. Of these, 640 reached actor selection alone and 512 reached no observed handler. None moved the fuse. This identifies a prompt where the planner needs to investigate scope and prerequisites before retrying.

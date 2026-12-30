# Hand solution oracles

An oracle judges a candidate solution by replaying its inputs on the pinned story. It describes what a hand solution accomplishes and which accomplishments depend on others. The planner has no access to the oracle. Keep the seed fixed when comparing two routes.

## Replay

Build the [solver and fixtures](../README.md#build). Extract only the typed inputs and seed of a winning script, then replay them in a new VM.

```sh
set -eo pipefail
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --play tests/scripts/zork1.rhai --seeds=1 --trace |
    jq -e 'select(.passed) | {seed, inputs: [.turns[1:][] | .input]}' >target/run.json
"$solver" target/zork1.z3 --oracle tests/oracles/zork1.json target/run.json
```

Use `-` in place of the run file to read standard input. A [candidate run](schema/run.json) has an unsigned 32-bit seed and an array of inputs. A string submits a line, including a blank one. Use `{"key":"enter"}` for a named [key](scripts.md) and `{"tick":true}` for a prompt timeout. Opening output is step zero. A key prompt continues the run. The VM rejects inputs that cannot be supplied at the current prompt.

The checker returns JSON and exits successfully only for a passing run. Validation and VM errors fail with a diagnostic. A route that the oracle rejects still has a verdict.

| Field | Meaning |
| --- | --- |
| `win` | Final state and last input reached the selected ending |
| `required` | The milestone expression succeeded |
| `met_at` | First eligible observation of each reached milestone |
| `early_at` | First observation before prerequisites were satisfied |
| `ready`, `blocked` | Outstanding milestones with and without satisfied prerequisites, including unused alternatives |
| `violation` | First forbidden state, missed deadline or failed invariant |
| `pending`, `responses` | Start of each outstanding obligation and count of completed responses |

A win with missing milestones may reveal an alternative strategy. Inspect the run before changing the graph. A passing run demonstrates one ordering. It does not prove every permitted ordering is playable or every declared edge is necessary.

## Model

The [version 1 JSON Schema](schema/oracle.json) describes the file format. The checker also validates the story digest, predicates, unique names, references and acyclicity. For example, this complete model covers the three endings of Border Zone.

```json
{
  "version": 1,
  "story_sha256": "58bee822373119873a42d4a074ebbf495c4834365c27b0426561324ec505897e",
  "milestones": [
    {"id": "contact", "reach": "pc=1bb57"},
    {"id": "crossing", "reach": "pc=12940", "after": ["contact"]},
    {"id": "last-chapter", "reach": "pc=2059f", "after": ["crossing"]}
  ],
  "require": ["last-chapter"],
  "win": "pc=2059f"
}
```

### History and ordering

A milestone latches once. `after` and `require` take an ID, a nonempty array requiring all its members, or `{"any":[...]}` for alternatives. Nest them to express complete alternative routes, such as `{"any":[["suit","coins"],["tank","stamps"]]}`. A milestone without prerequisites is eligible from the opening. Only the dependencies constrain order. The checker evaluates the graph in topological order and allows forward references.

- By default a prerequisite and its dependent can be satisfied by the same input. A persistent state that already held can count once the prerequisites hold.
- `strict: true` requires the prerequisites at an earlier boundary.
- `rising: true` requires a false-to-true transition at an eligible boundary. The initial value before the opening is false. Combine both flags to require a later event.
- A latched milestone survives subsequent state changes. Require simultaneous facts in a single predicate when they must hold together.

### State and events

`reach`, `win`, `never` and rule conditions use [goal atoms](goals.md#atoms) with nested `all`, `any` and `not`. The VM evaluates these at each input boundary. A PC or text condition describes just the segment that ended there. `win` is evaluated on the final segment. Optional `never` forbids a condition throughout, including the opening. Specify the story's loss condition explicitly.

| Additional atom | Meaning |
| --- | --- |
| `within=OBJECT:ANCESTOR` | Transitively contained, including direct containment. Use `in=` for direct containment only |
| `global:28=global:57` | Two current globals agree |
| `property:#26:45=property:#26:46` | Two current numeric properties agree |
| `byte:64=3`, `word:120=300` | Unsigned equality at a decimal byte address |
| `key`, `status=Ticks` | VM requests a key, or the upper window contains the text |

### Repeated obligations

A rule opens when `when` holds, including on step zero. `ensure` must hold on that boundary or within the next `within` inputs. Repeated triggers share the earliest outstanding deadline. An optional `while` must hold at every pending boundary through the one before the response. After a response the rule can trigger again on the next boundary. A pending rule at the end fails. Use game counters such as `turns<=70` or a clock predicate for game time, since the VM may consume different numbers of moves per input.

## Coverage

The [catalog models](../tests/oracles) cover each winnable scripted V3–V5 release. They record selected milestones of a hand strategy and the ending. Granularity varies. Zork I includes every treasure deposit. Some games check only major phases. The scripts retain the detailed actions. Hypochondriac and Mini-Zork II have [unwinnable releases](scripts.md#solutions). The pinned V6 stories lack VM playback support here.

| Example | What it exercises |
| --- | --- |
| [Zork I](../tests/oracles/zork1.json) | Independent treasure routes, the thief, nested containers, mining, score, map and barrow |
| [Suspended](../tests/oracles/suspended.json) | Robot locations, inventory and parallel repairs |
| [Moonmist](../tests/oracles/moonmist.json) and [Cutthroats](../tests/oracles/cutthroats.json) | Alternative evidence or objectives selected by game state |
| [Zork III](../tests/oracles/zork3.json) | Key before earthquake, repeated lake crossings, simultaneous inventory |
| [Nord and Bert](../tests/oracles/nordandbert.json) and [Sampler](../tests/oracles/sampler.json) | Independent scores, multiple endings and resets |

The [playback tests](../tools/test_scripts.py) check the scripts in declared and shuffled orders across seeds and the other Moonmist variants. Each successful run for a winnable release is replayed using only its typed inputs and seed.

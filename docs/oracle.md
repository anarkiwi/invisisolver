# Hand solution oracles

An oracle judges a candidate solution by replaying its inputs on the pinned story. It describes what a hand solution accomplishes and which accomplishments depend on others. The standalone `--plan` command works independently of the oracle. [Milestone search](zil.md#milestone-search) uses it to select goals. Keep the seed fixed when comparing two routes.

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
| `score` | Final V3 score field, null for timed or later stories |
| `death_banners` | Prompt or ending observations with a recognized death banner |
| `required` | The milestone expression succeeded |
| `first_at` | First observation of each milestone, independent of ordering |
| `missed` | Milestones whose first observation came too early to count in version 2 |
| `strategy_deviations` | Suggested predecessor and milestone pairs observed in reverse order or with the predecessor absent |
| `met_at` | First eligible observation of each reached milestone |
| `live_missing` | Previously achieved live milestones whose predicates are currently false |
| `early_at` | First observation before prerequisites were satisfied |
| `unprepared_at` | First occurrence that failed its previous-boundary check |
| `needs_preparation` | Ready milestones whose `before` condition is currently false |
| `ready`, `blocked` | Outstanding milestones with and without satisfied prerequisites, including unused alternatives |
| `execution` | State entries by milestone, each with a state name and input index |
| `violation` | First forbidden state, missed deadline or failed invariant |
| `pending`, `responses` | Start of each outstanding obligation and count of completed responses |

A win with missing milestones may reveal an alternative strategy. Inspect the run before changing the graph. A passing run demonstrates one ordering. It does not prove every permitted ordering is playable or every declared edge is necessary.

## Model

The [JSON Schema](schema/oracle.json) describes the file format. The checker also validates the story digest, predicates, unique names, references and acyclicity. For example, this complete model covers the three endings of Border Zone.

```json
{
  "version": 2,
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

Write new models with `version: 2`. By default a milestone latches once. The checker processes prerequisites before dependents and allows forward references. List order carries no scheduling information.

Set `"live": true` to require its `reach` predicate to hold again whenever the milestone is checked in `require`. List each such milestone directly in the final gate. Its original `met_at` still satisfies `after` and `earlier`. Restoration does not repeat the first achievement’s `before` check or execution machine. For example, borrowing a deposited treasure reopens its deposit without undoing later milestones. The audit records each restoration as another transition.

| Field | Meaning |
| --- | --- |
| `require` | Which milestones must count for a solution to pass. Requiring two milestones together leaves their relative order free. |
| `after` | Which milestones must already count when this milestone first occurs. The same input boundary is allowed. |
| `before` | A predicate that must hold at the prompt immediately preceding the input that reaches the milestone |
| `{"earlier":"id"}` in `after` | Require just this predecessor on a strictly earlier boundary, including inside an alternative |
| `strict: true` | All prerequisites for this milestone must count on earlier boundaries. |
| `live: true` | A required milestone must still hold at the end. Temporary losses reopen it. |
| `rising: true` | Allow a later false-to-true transition if an earlier occurrence was premature. The value before opening is false. |
| `strategy_after` | IDs normally observed first in the hand strategy. These never affect eligibility, required membership or the verdict. |

Both `after` and `require` take an ID, a nonempty array requiring all its members, or `{"any":[...]}` for alternatives. Nest them to express complete alternative routes, such as `{"any":[["suit","coins"],["tank","stamps"]]}`. An early milestone disqualifies that branch only. A different branch may still succeed. The checker validates references and rejects cycles including contradictory strategy preferences.

A gate such as `"after":[{"earlier":"unlock"},"enter"]` allows entry to coincide with the new milestone while requiring an earlier unlock. The `earlier` form is specific to version 2 milestone dependencies. Use ordinary IDs in `require`.

The difference between history and current state matters for consumable items. A milestone can require an earlier acquisition through `after` and actual possession through `before`. For instance, the coal must still be in the closed machine immediately before the input that creates the diamond. The action may consume the coal. No previous prompt exists at step zero, so a milestone with `before` cannot count at opening. A premature occurrence follows the same `rising` rules as an ordering miss. An unsatisfied `before` can guide preparation when there is no explicit execution target. Replay checks every `before` even when an execution machine supplies a different target.

For example, the following ordering fragment requires both tasks. Either may come first. The dam must be enabled before or on the input that opens it.

```json
{
  "milestones": [
    {"id": "defeat-thief", "reach": "out=thief"},
    {"id": "enable-dam", "reach": "global:88=1", "strategy_after": ["defeat-thief"]},
    {"id": "open-dam", "reach": "global:56=1", "after": ["enable-dam"]}
  ],
  "require": ["defeat-thief", "open-dam"]
}
```

A latched milestone survives subsequent state changes. Require simultaneous facts in a single predicate when they must hold together. Separate independent actions when only one enables a later step. For example, opening the trophy case enables deposits independently of acquiring the sword.

Version 1 remains readable. Its default counts a persistent fact again when its prerequisites become eligible. To migrate, compare `first_at` with `met_at` and inspect `early_at`. Remove accidental ordering, move preferences to `strategy_after`, or require a fresh transition with `rising`. Include independently required milestones in `require` when removing their last dependency path.

### Execution within a milestone

A version 2 milestone may have an `execution` machine. Independent milestones can run their machines concurrently. This fragment from [Zork I](../tests/oracles/zork1.json) makes losing the sword a reason to rearm.

```json
{
  "initial": "arm",
  "states": [
    {"id": "arm", "target": "in=sword:cretin",
     "transitions": [{"when": "in=sword:cretin", "to": "fight"}]},
    {"id": "fight", "via": "in=sword:cretin",
     "transitions": [{"when": {"not": "in=sword:cretin"}, "to": "arm"}]}
  ]
}
```

The machine starts once the milestone is ready and its optional `execution.when` predicate holds. At each observation, including activation, the first matching transition fires at most once. Every state must be reachable from `initial`. Loops are allowed. Reaching the parent milestone takes priority and ends the machine.

In `--execute`, a state's `target` guides search and defaults to the milestone predicate. A `via` atom selects final writers that require that fact, leaving prerequisite planning unrestricted. Neither hint is required for replay success. Use a transition guard to specify when to advance.

A state's optional `while` predicate must hold after transition processing. A positive `within` gives the number of additional inputs allowed to exit the state or reach the milestone. The last input counts. Reentry resets the deadline. Both constraints apply during replay and search. Violations permanently reject that route.

### Game move budgets

A version 2 execution state or response rule may specify `"budget":{"global":2,"limit":3}`. This permits up to three increments of global 2 from state entry or the first pending trigger, including the command that changes state, reaches the milestone or responds. In score-based V3 games this global counts moves. Choose the story's own increasing global for other clocks. The monitor accumulates unsigned 16-bit differences at each input boundary. A reset or a decreasing countdown is unsuitable. Each observation must span fewer than 65,536 increments.

A free input costs zero moves. A multi-turn input can overshoot the limit even when it achieves the target. Reentering a state starts a fresh budget. Repeated triggers of the same pending rule do not reset its budget. Specify both `within` and `budget` when both limits apply. A rule needs at least one. A violation reports the counter, elapsed increment and allowance remaining before the failing input.

Use transitions back to a preparation state for retryable opportunities. For example, a match can go out while lighting the candles. The Zork I model returns to the strike state if the match is no longer lit. An expired opportunity alone need not disqualify a route.

### Auditing order

Use a winning counterexample to disprove a proposed order. The [playback regressions](../tools/test_scripts.py) open the dam before defeating the thief in Zork I, retrieve the amulet before the timed key in Zork III, and repair communications before fetching the shuttle card in Planetfall. Each asserts that the original VM reaches the win and the recorded observations retain their order.

In Suspect the folder is acquired before retrieving the paper. In Suspended the robot passes through Main Supply on its way to Middle Supply. Its later return is a distinct event, modeled with `rising`. Sherlock names all four gems needed for the bribe. The order among their independent acquisition routes is free.

A strategy preference can also record an unverified scheduling choice. Treat remaining hard edges as claims about the modeled hand solution. Successful replays alone cannot establish necessity across all ways of winning.

### State and events

`before`, `reach`, `win`, `never` and rule conditions use [goal atoms](goals.md#atoms) with nested `all`, `any` and `not`. The VM evaluates these at each input boundary. A PC or text condition describes just the segment that ended there. `win` is evaluated on the final segment. Optional `never` forbids a condition throughout, including the opening. Specify the story's loss condition explicitly.

| Additional atom | Meaning |
| --- | --- |
| `within=OBJECT:ANCESTOR` | Transitively contained, including direct containment. Use `in=` for direct containment only |
| `contents:cretin=0`, `contents:#108>=2` | Count direct children of an actor or container. A filled bag counts once. A state target can describe required capacity even if no unloading action has been inferred. |
| `global:28=global:57` | Two current globals agree |
| `property:#26:45=property:#26:46` | Two current numeric properties agree |
| `byte:64=3`, `word:120=300` | Unsigned equality at a decimal byte address |
| `key`, `status=Ticks` | VM requests a key, or the upper window contains the text |

### Repeated obligations

A rule opens when `when` holds, including on step zero. When `within` is set, `ensure` must hold on that boundary or within the next `within` inputs. Repeated triggers share the earliest outstanding deadline. An optional `while` must hold at every pending boundary through the one before the response. After a response the rule can trigger again on the next boundary. A pending rule at the end fails. Use game counters such as `turns<=70` or a clock predicate for game time, since the VM may consume different numbers of moves per input.

## Coverage

The [catalog models](../tests/oracles) cover each winnable scripted V3–V5 release. They record selected milestones of a hand strategy and the ending. Granularity varies. Zork I includes every treasure deposit. Some games check only major phases. The scripts retain the detailed actions. Hypochondriac and Mini-Zork II have [unwinnable releases](scripts.md#solutions). The pinned V6 stories lack VM playback support here.

| Example | What it exercises |
| --- | --- |
| [Zork I](../tests/oracles/zork1.json) | Independent treasure routes, the thief, nested containers, mining, score, map and barrow |
| [Suspended](../tests/oracles/suspended.json) | Robot locations, inventory and parallel repairs |
| [Moonmist](../tests/oracles/moonmist.json) and [Cutthroats](../tests/oracles/cutthroats.json) | Alternative evidence or objectives selected by game state |
| [Zork III](../tests/oracles/zork3.json) | Key before earthquake, repeated lake crossings timed by the swimming callback, simultaneous inventory |
| [Nord and Bert](../tests/oracles/nordandbert.json) and [Sampler](../tests/oracles/sampler.json) | Independent scores, multiple endings and resets |

The [playback tests](../tools/test_scripts.py) check the scripts in declared and shuffled orders across seeds and the other Moonmist variants. Each successful run for a winnable release is replayed using only its typed inputs and seed.

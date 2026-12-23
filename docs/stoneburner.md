# Stoneburner experiments

Stoneburner schedules development runs and records paired comparisons. The project owner decides whether to accept a nomination. The standalone Rust game solver requires no Python packages. Run from the repository root after the [release build and fixture setup](../README.md). Use Python 3.12+ and the [pystoneburner release](https://pypi.org/project/pystoneburner/) pinned in `requirements.txt`. Use a private, fresh output directory on storage with reliable SQLite locking.

```sh
umask 077
python3 -m venv target/framework-env
. target/framework-env/bin/activate
python -m pip install -r requirements.txt
```

## Choose the evaluator

| Input | Run | Primary evidence |
|---|---|---|
| Fixed commands | [Literal policies](evaluation.md) | Fresh replay, route length and executed probes |
| Story-only finite rules and fixed terminal queries | [Timed search](budget.md) | Verified traces and offline solution progress |
| Generated actions and goal fixtures | [Planner studies](planning.md) | Progress across individual and joint goals |
| Demonstration-derived operators | [Assisted IR panel](ir-panel.md) | Retained operators and full-game replay |
| Exported IR panel models | [Ordering constraints](constraint-ablation.md) | Supplied prerequisites and scheduling work |
| One withheld operator per case | [Operator recovery](operators.md) | Deletion controls and verified repairs |

## Compare literal policies

```sh
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --limit 1
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --resume >target/dev.json
python tools/study.py target/navigation tests/study-stories.json exact world-globals world --protect-work >target/navigation.json
```

The first policy is the baseline. Stoneburner schedules the remaining pool with a total attempt budget equal to the number of challengers. Omit `--limit` to run the entire pool. Use `--resume` with the original arguments to dispatch eligible candidates. Failed and expired attempts consume budget. The ledger can retry an arm while budget remains. A retry keeps existing evidence and writes a fresh directory with the policy name as its prefix. Inspect them with `stoneburner --db target/dev/study.sqlite history "$study"` after reading the study ID below.

The runner checks the saved manifest, suite, framework version, executable, story digests and ledger before resuming. Start a fresh study when any inputs change. Each run writes a development ledger, frozen plan, suite and per-policy bundles with the complete native [paired study](evaluation.md) reports. Keep the binary and inputs unchanged during a run. Arm IDs include the executable SHA-256. Cases sharing a story digest count as one sampling unit. A rebuild can change a digest without adding independent evidence.

## Direct a repair

Stoneburner 0.5.0 can schedule a candidate to recover cases lost by another candidate. List each parent before its child. For example, compare both world projections against exact search.

```sh
python tools/study.py target/repair tests/study.json exact world world-globals \
  --repair world world-globals --protect-work --limit 1
python tools/study.py target/repair tests/study.json exact world world-globals \
  --repair world world-globals --protect-work --resume >target/repair.json
jq '.repairs, .arms' target/repair.json
```

Repeat `--repair PARENT CHILD` for additional interventions. Each child has one parent and is eligible only when that parent misses a baseline solve. If there are no such losses, its budget stays unused. Case names identify replay outcomes and story digests identify clusters. The [Repairs API](https://github.com/anarkiwi/stoneburner/blob/main/docs/usage.md#directed-repairs) ranks eligible interventions before the next exploration. The ledger leases the selected arm and stores the proposal and measurements. Resume reconstructs the history from verified replay witnesses.

Read `restored`, `unresolved`, `sacrificed` and `progress` under the child. Progress requires restoring at least one target while keeping every parent solve. The ordinary paired comparison against the incumbent still governs nomination, including length and protected work. Only development accepts repair options.

## Compare solver revisions

Save the reference executable before editing the game solver. Both builds must implement the single-policy `--evaluate` interface. Reuse the same fixtures for both builds. For example, after the initial release build and before changing exact search, run

```sh
cp target/release/invisisolver target/reference
```

After editing, run

```sh
cargo build --release --locked
for suite in study study-stories; do
    python tools/study.py "target/revision-$suite" "tests/$suite.json" exact exact \
        --baseline-solver target/reference --protect-work >"target/revision-$suite.json" || exit 1
done
```

The reference executes only the first policy. The candidate executable defaults to `target/release/invisisolver`. Use `--solver` to change it. The frozen protocol records both executable digests and requires distinct build and policy pairs. Repeat the same executable options during resume or confirmation. Keep each run in its own directory.

The Rust worker emits one policy's observations. The Python adapter checks paired case identities and sends exact measurements to Stoneburner. Use [the policy list](evaluation.md#evaluate-a-policy) to distinguish game search from diagnostic probe strategies.

## Read a decision

```sh
study=$(jq -er .study target/dev.json)
arm=$(jq -er .candidate target/dev/world-globals/comparison.json)
stoneburner --db target/dev/study.sqlite explain "$study" "$arm" --coordinate switches executed
jq '.arms, .conflicts, .frontier, .verdict_frontier' target/navigation.json
```

* `solved` compares replay-verified success on every case. Its witness includes the route, final response and stop reason for each side.
* `length` minimizes the number of inputs when both policies solve the case.
* `executed` counts probes including the final parallel batch. It is diagnostic by default. Add `--protect-work` to require no increase on cases both policies solve. Ordered probes up to the first hit appear as `turns` in its witness.

When either side misses, Stoneburner records neutral length and work verdicts without deltas. The numeric frontier excludes such incomplete vectors. Use `verdict_frontier` to compare gains, ties and losses across all cases. Raw measurements retain actual probe counts and use `null` for absent route lengths.

Stoneburner verifies exact integer effects and the shared baseline measurements. The solver checks replay in a fresh VM. The runner validates the case inventory, story identity, policy, seed, command vocabulary, goal output and bounds. A failed solver process records an invalid attempt and stops the run.

A nomination needs a gain with no required losses. Check both suites. CI compares `world-globals` to `exact` through Stoneburner, checks that every case is solved and requires an executed-work gain on the timed lock. It tests both probe and game search policies.

## Development finding

On the checked-in cases, the object-only key loses all three synthetic goals. Adding globals recovers the switches and clock. Preserving the VM frames also recovers the signal saved in a local variable. Against exact search, the resulting `world-globals` policy keeps all five verified route lengths and reduces executed probes on the timed lock from 186 to 168. Both navigation cases tie. These are development results. The default remains exact.

## Triage a missed Zork I ending

The [victory search](victory.md) generates commands from the story. Use the development adapter to compare retained-state limits on the same build. For a revision comparison use the same `victory-N` twice with `--baseline-solver`. Both binaries must emit victory triage data.

```sh
python tools/study.py target/barrow tests/study-victory.json victory-5000 victory-50000 \
  --protect-work >target/barrow.json
study=$(jq -er .study target/barrow.json)
arm=$(jq -er .candidate target/barrow/victory-50000/comparison.json)
stoneburner --db target/barrow/study.sqlite explain "$study" "$arm" --coordinate barrow score_gap
jq '.measurements.barrow' target/barrow/victory-50000/evidence.json
```

Each arm uses release 119, dfrotz seed 1 and two Rayon workers to fix batch size. The executable digest binds the command generator and order. The frozen plan records the story digest, ending, worker count and limits. Keep the evidence private. Confirmation is disabled for this single-story workflow.

* Check `search.triage.stop` first. A `budget` stop means a fresh successor could not be retained. A `frontier` stop means no queued states remain. Only a replayed `goal` counts as solved.
* `score_gap` subtracts the replayed score from the decoded victory threshold. `deposited` counts treasure IDs in the case on that route. For a win both describe the prompt before the ending command. `rooms` counts distinct room IDs across all retained states including the root.
* `turns` counts ordered probes. Each retains a non-root state, fails width-one novelty (`novelty_pruned`), loses cumulative base points (`point_losses`), ends without the goal (`terminal`), or triggers the goal or budget stop. `executed` includes the rest of the parallel batch. `since_gain` counts ordered probes since the last strict score improvement, or all probes if none improved. The best score is observed before novelty and capacity checks.
* These diagnostic coordinates remain visible on misses. Counts depend on the limit. A high rejection count alone cannot identify a discarded winning route. Only solved cases on both sides get route length and work deltas. Partial gains cannot earn a nomination.

## Confirm a nomination

The bundled suites are development evidence. Reserve genuinely independent stories and keep their output private. The coordinator can run the following once for a nominated candidate with a gain on the chosen primary metric. Set `SEALED_SUITE` to the independent manifest and `PRIVATE_OUT` to a new directory.

```sh
python tools/study.py "$PRIVATE_OUT" "$SEALED_SUITE" exact world-globals \
  --protect-work --confirm-from target/dev --primary executed
```

The ledger locks the candidate, protocol, primary metric and new story digests before the solver runs. Choose `solved`, `length` or a protected `executed` gain. One confirmation read is available per incumbent revision. Failure consumes that opportunity. The development ledger receives the aggregate outcome and digest. The confirmation report stays in the private directory.

A recommendation leaves the incumbent unchanged. Only the project owner should authorize [explicit acceptance](https://github.com/anarkiwi/stoneburner/blob/main/docs/usage.md#confirmation). Keep one ledger for the campaign and enforce independence across other ledgers separately.

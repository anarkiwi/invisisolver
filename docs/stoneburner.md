# Stoneburner experiments

Stoneburner owns development scheduling, comparisons and promotion decisions. The Rust solver requires no Python packages. Its worker, `invisisolver --evaluate SUITE POLICY`, runs one policy (`exact`, `world`, `world-globals`, experimental [`discovery`](discovery.md) or [`guided`](guided.md), see [search](search.md#state-keys)) on a suite of cases and prints its measurements. `tools/study.py` pairs two such runs case by case and hands them to Stoneburner. Run from the repository root after the [release build and fixture setup](../README.md). Use Python 3.12+ and the [pystoneburner release](https://pypi.org/project/pystoneburner/) pinned in `requirements.txt`. Use a private, fresh output directory on storage with reliable SQLite locking.

```sh
python3 -m venv target/framework-env
. target/framework-env/bin/activate
python -m pip install -r requirements.txt
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --limit 1
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --resume >target/dev.json
python tools/study.py target/navigation tests/study-stories.json exact world-globals world --protect-work >target/navigation.json
```

The first policy is the baseline. Stoneburner schedules the remaining pool with a total attempt budget equal to the number of challengers. Omit `--limit` to run the entire pool. Use `--resume` with the original arguments to dispatch eligible candidates. Failed and expired attempts consume budget. The ledger can retry an arm while budget remains. A retry keeps existing evidence and writes a fresh directory with the policy name as its prefix. Inspect them with `stoneburner --db target/dev/study.sqlite history "$study"` after reading the study ID below.

The runner checks the saved manifest, suite, framework version, executable, story digests and ledger before resuming. Start a fresh study for changed inputs. Each run writes a development ledger, frozen plan, suite and per-policy bundles with the complete native reports. Keep the binary and inputs unchanged during a run. Arm IDs include the executable SHA-256. Cases sharing a story digest count as one sampling unit. A rebuild can change a digest without adding independent evidence.

## Suites

A suite is a JSON list of cases. Each has a `name`, `story` path, `seed`, text `goal`, `commands`, `depth` and `budget`, the most commands to run. [tests/study.json](../tests/study.json) has compiled puzzles and [tests/study-stories.json](../tests/study-stories.json) has short goals in Zork I and Suspended. The worker reports for each case the route, which it has replayed from a fresh start, the commands `executed`, the ordered `turns` up to the hit and why it stopped: `goal`, `budget`, `depth` or `frontier`.

## Direct a repair

Stoneburner can schedule a candidate to recover cases lost by another candidate. List each parent before its child. For example, compare both world projections against exact search.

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

Save the reference executable before editing the game solver. Reuse the same fixtures for both builds. For example, after the initial release build and before changing exact search, run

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

The Rust worker emits one policy's observations. The Python adapter checks paired case identities and sends exact measurements to Stoneburner.

## Read a decision

```sh
study=$(jq -er .study target/dev.json)
arm=$(jq -er .candidate target/dev/world-globals/comparison.json)
stoneburner --db target/dev/study.sqlite explain "$study" "$arm" --coordinate switches executed
jq '.arms, .conflicts, .frontier, .verdict_frontier' target/navigation.json
```

* `solved` compares replay-verified success on every case. Its witness includes the route, final response and stop reason for each side.
* `length` minimizes the number of inputs when both policies solve the case.
* `executed` counts commands run, including the rest of the final parallel batch. It is diagnostic by default. Add `--protect-work` to require no increase on cases both policies solve. Ordered commands up to the first hit appear as `turns` in its witness.

When either side misses, Stoneburner records neutral length and work verdicts without deltas. The numeric frontier excludes such incomplete vectors. Use `verdict_frontier` to compare gains, ties and losses across all cases. Raw measurements retain actual command counts and use `null` for absent route lengths.

Stoneburner verifies exact integer effects and the shared baseline measurements. The solver checks replay in a fresh machine. The runner validates the case inventory, story identity, policy, seed, command vocabulary, goal output and bounds. A failed solver process records an invalid attempt and stops the run.

A nomination needs a gain with no required losses. Check both suites. CI compares `world-globals` to `exact` through Stoneburner on both and checks that every case is solved.

## Confirm a nomination

The bundled suites are development evidence. Reserve genuinely independent stories and keep their output private. The coordinator can run the following once for a nominated candidate with a gain on the chosen primary metric. Set `SEALED_SUITE` to the independent manifest and `PRIVATE_OUT` to a new directory.

```sh
python tools/study.py "$PRIVATE_OUT" "$SEALED_SUITE" exact world-globals \
  --protect-work --confirm-from target/dev --primary executed
```

The ledger locks the candidate, protocol, primary metric and new story digests before the solver runs. Choose `solved`, `length` or a protected `executed` gain. One confirmation read is available per incumbent revision. Failure consumes that opportunity. The development ledger receives the aggregate outcome and digest. The confirmation report stays in the private directory.

A recommendation leaves the incumbent unchanged. Only the project owner should authorize [explicit acceptance](https://github.com/anarkiwi/stoneburner/blob/main/docs/usage.md#confirmation). Keep one ledger for the campaign and enforce independence across other ledgers separately.

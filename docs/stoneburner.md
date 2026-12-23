# Stoneburner experiments

Stoneburner owns development scheduling, comparisons and promotion decisions. The standalone Rust game solver requires no Python packages. Run from the repository root after the [release build and fixture setup](../README.md). Use Python 3.12+ and the [pystoneburner release](https://pypi.org/project/pystoneburner/) pinned in `requirements.txt`. Start with a clean environment when upgrading from the GitHub archive because both distributions install the same `stoneburner` package. Use a private, fresh output directory on storage with reliable SQLite locking.

```sh
python3 -m venv target/framework-env
. target/framework-env/bin/activate
python -m pip install -r requirements.txt
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --limit 1
python tools/study.py target/dev tests/study.json exact world-globals world --protect-work --resume >target/dev.json
python tools/study.py target/navigation tests/study-stories.json exact world-globals world --protect-work >target/navigation.json
```

The first policy is the baseline. Stoneburner schedules the remaining pool with one reserved attempt per policy. Omit `--limit` to run the entire pool. Use `--resume` with the original arguments to dispatch previously unreserved candidates. Failed and interrupted attempts consume their reservation. Inspect them with `stoneburner --db target/dev/study.sqlite history "$study"` after reading the study ID below.

The runner checks the saved manifest, suite, framework version, executable, story digests and ledger before resuming. Start a fresh study for changed inputs or older archive-based plans. Each run writes a development ledger, frozen plan, suite and per-policy bundles with the complete native [paired study](peers.md) reports. Keep the binary and inputs unchanged during a run. Arm IDs include the executable SHA-256. Cases sharing a story digest count as one sampling unit. A rebuild can change a digest without adding independent evidence.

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

The Rust worker emits one policy's observations. The Python adapter checks paired case identities and sends exact measurements to Stoneburner. This replaces the former Rust `--study` scorecard. Use [the policy list](peers.md#evaluate-a-policy) to distinguish game search from diagnostic probe strategies.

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

## Confirm a nomination

The bundled suites are development evidence. Reserve genuinely independent stories and keep their output private. The coordinator can run the following once for a nominated candidate with a gain on the chosen primary metric. Set `SEALED_SUITE` to the independent manifest and `PRIVATE_OUT` to a new directory.

```sh
python tools/study.py "$PRIVATE_OUT" "$SEALED_SUITE" exact world-globals \
  --protect-work --confirm-from target/dev --primary executed
```

The ledger locks the candidate, protocol, primary metric and new story digests before the solver runs. Choose `solved`, `length` or a protected `executed` gain. One confirmation read is available per incumbent revision. Failure consumes that opportunity. The development ledger receives the aggregate outcome and digest. The confirmation report stays in the private directory.

A recommendation leaves the incumbent unchanged. Only the project owner should authorize [explicit acceptance](https://github.com/anarkiwi/stoneburner/blob/v0.1.0/docs/usage.md#confirmation). Keep one ledger for the campaign and enforce independence across other ledgers separately.

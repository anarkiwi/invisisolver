# Stoneburner experiments

Run from the repository root after the [release build and fixture setup](../README.md). Use Python 3.12+ and the [pystoneburner release](https://pypi.org/project/pystoneburner/) pinned in `requirements.txt`. Start with a clean environment when upgrading from the GitHub archive because both distributions install the same `stoneburner` package. Use a private, fresh output directory on storage with reliable SQLite locking.

```sh
python3 -m venv target/framework-env
. target/framework-env/bin/activate
python -m pip install -r requirements.txt
python tools/study.py target/dev tests/study.json edges globals all --protect-work --limit 1
python tools/study.py target/dev tests/study.json edges globals all --protect-work --resume >target/dev.json
python tools/study.py target/navigation tests/study-stories.json edges globals all --protect-work >target/navigation.json
```

The first policy is the baseline. Stoneburner schedules the remaining pool with one reserved attempt per policy. Omit `--limit` to run the entire pool. Use `--resume` with the original arguments to dispatch previously unreserved candidates. Failed and interrupted attempts consume their reservation. Inspect them with `stoneburner --db target/dev/study.sqlite history "$study"` after reading the study ID below.

The runner checks the saved manifest, suite, framework version, executable, story digests and ledger before resuming. Start a fresh study for changed inputs or older archive-based plans. Each run writes a development ledger, frozen plan, suite and per-policy bundles with the complete native [paired study](peers.md) reports. Keep the binary and inputs unchanged during a run. Arm IDs include the executable SHA-256. Cases sharing a story digest count as one sampling unit. A rebuild can change a digest without adding independent evidence.

## Read a decision

```sh
study=$(jq -er .study target/dev.json)
arm=$(jq -er .candidate target/dev/globals/comparison.json)
stoneburner --db target/dev/study.sqlite explain "$study" "$arm" --coordinate switches solved
jq '.arms, .conflicts, .frontier, .verdict_frontier' target/navigation.json
```

* `solved` compares replay-verified success on every case. Its witness includes the route, final response and stop reason for each side.
* `length` minimizes the number of inputs when both policies solve the case.
* `executed` counts probes including the final parallel batch. It is diagnostic by default. Add `--protect-work` to require no increase on cases both policies solve. Ordered probes up to the first hit appear as `turns` in its witness.

When either side misses, Stoneburner records neutral length and work verdicts without deltas. The numeric frontier excludes such incomplete vectors. Use `verdict_frontier` to compare gains, ties and losses across all cases. Raw measurements retain actual probe counts and use `null` for absent route lengths.

Stoneburner verifies exact integer effects and the shared baseline measurements. The solver checks replay in a fresh VM. The runner validates the case inventory, story identity, policy, seed, command vocabulary, goal output and bounds. A failed solver process records an invalid attempt and stops the run.

A nomination needs a gain with no required losses. On the development fixtures, globals recovers both timed goals. Exhaustive search spends extra probes on the signal case. On the navigation fixtures, both alternatives spend extra probes on the Zork I house case. Inspect these separately before choosing a policy.

## Confirm a nomination

The bundled suites are development evidence. Reserve genuinely independent stories and keep their output private. The coordinator can run the following once for a nominated candidate with a gain on the chosen primary metric. Set `SEALED_SUITE` to the independent manifest and `PRIVATE_OUT` to a new directory.

```sh
python tools/study.py "$PRIVATE_OUT" "$SEALED_SUITE" edges globals \
  --protect-work --confirm-from target/dev --primary solved
```

The ledger locks the candidate, protocol, primary metric and new story digests before the solver runs. Choose `solved`, `length` or a protected `executed` gain. One confirmation read is available per incumbent revision. Failure consumes that opportunity. The development ledger receives the aggregate outcome and digest. The confirmation report stays in the private directory.

A recommendation leaves the incumbent unchanged. Only the project owner should authorize [explicit acceptance](https://github.com/anarkiwi/stoneburner/blob/v0.1.0/docs/usage.md#confirmation). Keep one ledger for the campaign and enforce independence across other ledgers separately.

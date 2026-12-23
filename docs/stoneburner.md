# Stoneburner experiments

Run from the repository root after the [release build and fixture setup](../README.md). The optional runner uses Python 3.12 and the Stoneburner revision pinned in `requirements.txt`. Use a private, fresh output directory on storage with reliable SQLite locking.

```sh
python3 -m venv target/study-env
. target/study-env/bin/activate
python -m pip install -r requirements.txt
python tools/study.py target/dev tests/study.json edges globals all --protect-work >target/dev.json
python tools/study.py target/navigation tests/study-stories.json edges globals all --protect-work >target/navigation.json
```

The first policy is the baseline. Every other policy consumes one reserved attempt against that baseline. Each run writes a development ledger, frozen plan, suite and per-policy bundles with the complete native [paired study](peers.md) reports. Keep the binary and inputs unchanged during a run. Arm IDs include the executable SHA-256. Cases sharing a story digest count as one sampling unit. A rebuild can change a digest without adding independent evidence.

## Read a decision

```sh
study=$(jq -er .study target/dev.json)
arm=$(jq -er .candidate target/dev/globals/comparison.json)
stoneburner --db target/dev/study.sqlite explain "$study" "$arm" --coordinate switches cost
jq '.arms, .conflicts, .frontier, .verdict_frontier' target/navigation.json
```

* `cost` minimizes replayed input count per case. A bounded miss costs depth plus one. The witness includes the route, final response and stop reason for each side.
* `executed` records actual probes including the final parallel batch. It is diagnostic. Ordered probes up to the first hit appear as `turns` in its witness.
* `--protect-work` adds a required `work` metric. Successful searches pay executed probes. Misses pay the entire case budget, so stopping earlier on an unsolved case earns no credit. This allows a faster equal-length solution to qualify and blocks extra work on an already solved case.

Stoneburner verifies exact integer effects and the shared baseline measurements. The solver checks replay in a fresh VM. The runner validates the case inventory, story identity, policy, seed, command vocabulary, goal output and bounds. A failed solver process records an invalid attempt and stops the run.

A nomination needs a gain with no required losses. The numeric frontier compares magnitudes and the verdict frontier compares gain, tie and loss. On the development fixtures, globals recovers both timed goals. Exhaustive search spends extra probes on the signal case. On the navigation fixtures, both alternatives spend extra probes on the Zork I house case. Inspect these separately before choosing a policy.

These suites are development evidence. The runner never accepts an incumbent or consumes a sealed confirmation. Use [Stoneburner’s confirmation workflow](https://github.com/anarkiwi/stoneburner/blob/8623c8eb866f0922bd1f2a769e2b05856273ecbd/docs/usage.md#confirmation) with independent puzzles for promotion.

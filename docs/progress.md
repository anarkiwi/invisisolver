# Progress towards a verified solution

Measure how much of one route survives independent replay at each probe budget. Each search starts from boot. The benchmark sends only the seed and returned inputs to a separate [oracle](oracle.md) process. A partial result is valid data. A mismatch between planner and replay fails the benchmark.

## Run

Build the release solver, install the [Python dependencies](../README.md#verify) and prepare [matching stories and recovered IR](solve.md#verify-the-catalog-subset). Keep reports private. The following commands use the same Zork I release for three levels of assistance.

```sh
set -eu
umask 077
story=target/stories/zork1
oracle=tests/oracles/zork1.json
ir=target/ir/zork1.json
python -m tools.progress "$story" "$oracle" --case house >target/literal.json
python -m tools.progress "$story" "$oracle" --model "$ir" \
    --seeds 1 2 3 --budgets 100 1000 10000 >target/causal.json
python -m tools.progress "$story" "$oracle" --model "$ir" \
    --domain tests/domains/zork1.json --budgets 10000 >target/assisted.json
jq -r '.series[].runs[] | [.seed,.budget,.probes,.replay.retained,
    .replay.score,.search.probes_since_progress,.replay.passed] | @tsv' target/causal.json
jq '.series[-1].runs[0].replay | {ready,needs_preparation,dependencies}' target/causal.json
```

For Suspended use `suspended` for the story, oracle, IR and domain names and `--case poet`. Its catalog release differs from the short test fixture. The benchmark checks the story digest against the oracle before running.

| Options | Search inputs |
| --- | --- |
| `--case NAME` | [Guided](guided.md) search gets a text goal, ordered command list and depth from `--suite` (default [short cases](../tests/study-stories.json)). The positional story and requested seeds and budgets replace the suite values. The oracle is withheld until replay. |
| `--model PATH` | [Causal](zil.md#causal-scheduling) search gets the milestone graph and recovered IR or hand-written rules. |
| `--model PATH --destination` | [Destination routing](navigation.md) uses the same inputs and budget as causal planning. |
| `--model PATH --domain PATH` | [Full planner](solve.md) also gets expeditions and puzzle methods. |

The defaults are seed 1, budgets 100, 1,000 and 10,000, and planner depth 600. Use `--solver` to select a binary and `--depth` to change planner depth. The report identifies the inputs by SHA-256. `supplied` counts available methods or rules. Establishing which are indispensable requires removing them and rerunning the search.

## Compare saved runs

```sh
python -m tools.progress --table target/causal.json target/assisted.json >target/comparison.tsv
```

The table has one row per run, including misses. It recomputes `efficiency` from saved counts and needs no story or executable. Empty cells and JSON nulls indicate unavailable measurements or undefined ratios. Compare identical story, oracle, depth, seed and budget before attributing a change to search policy. The table abbreviates the story digest. Check the full input digests and supplied methods in the reports.

| Run field | Interpretation |
| --- | --- |
| `efficiency.probes_per_retained` | Probes per retained milestone including those met at startup. Use `replay.probes_per_new` to exclude startup. |
| `efficiency.duplicate_fraction` | Duplicate states divided by all states checked for duplication. The denominator adds duplicates to planner expansions or guided fresh states. |
| `efficiency.parser_match_fraction` | Modeled commands with a compatible dispatch divided by all modeled commands. A dispatch can still fail to achieve the intended effect. |
| `efficiency.candidate_gates`, `efficiency.missing_facts` | Distinct candidate access conditions and distinct prerequisites observed missing across all branches. These are hypotheses. [Recovery](parser.md#recover-from-a-refusal) counts repeated openings and suppressed commands separately. |

The observed frontier `search.pending` counts queued command probes. Different commands can reach the same state and an untried command can unlock further choices. The total remaining state space and distance to victory are unknown.

## Interpret the report

- Each entry in `series` reports wins over all requested seeds. A win requires `replay.passed`, including the ending, required milestone expression, safety rules and pending obligations. A guided miss has `replay: null` because there is no returned route to judge. The mean over replays excludes these misses. A hit on a short text goal can still fail the full oracle.
- `retained` counts eligible observations minus lost live milestones. `coverage` divides by all declared milestones, including alternatives. A valid win can have coverage below one. `new` excludes step-zero achievements. `probes_per_new` divides actual search probes by that gain and is null at zero gain. Replay work is separate.
- `live_retained` and `live_total` track obligations such as Zork I treasure deposits. `score` reads the V3 score field where available. Its interpretation depends on the release. `death_banners` counts replay boundaries with a recognized banner. Silent deaths need a story-specific exclusion. Inspect `violation` separately.
- `ready` means that ordering permits the next step. Check `needs_preparation` and available actions before assuming reachability. `dependencies` shows each blocked step's remaining ordering gate, preserving alternatives. `missed` lists lost opportunities. A borrowed live item retains its first achievement time for ordering.
- For causal and destination search, `last_progress_probe` marks the last strict increase in best retained count or a win. `probes_since_progress` includes work on intermediate targets. `actions_per_expansion` divides queued actions by distinct expanded states. Prunes count a death banner first, then an oracle violation, then an impossible required gate.
- For guided search, `children_per_parent` divides next-frontier states by parents across completed transitions within each pass. `candidate_links` counts retry opportunities after observed input changes. `resolved_links` counts such links on the returned route. Both count occurrences. `skipped_deaths` counts deferred actions with a prior fatal result. `survived` counts observed callback protections across branches. These observations cannot establish necessity or how many lives were saved.

## Development measurements

With recovered IR, causal search, depth 600 and seeds 1, 2 and 3 in order, the retained milestone counts were as follows.

| Probe budget | Zork I out of 48 | Suspended out of 9 |
| ---: | --- | --- |
| 100 | 4, 3, 4 | 4, 4, 4 |
| 1,000 | 20, 15, 9 | 4, 4, 4 |
| 10,000 | 32, 30, 21 | 4, 4, 4 |

Suspended last gained a milestone at probe 23 on each seed. Its next ordering gates permit camera and fuse. Zork I seed 1 retained 14 of 19 deposits and scored 262 of 350. Its remaining branches start at light-candles, recover-buoy, unearth-scarab, lower-basket and figurine. Neither causal run series produced a win.

At 10,000 probes and seeds 1 through 10 the assisted planner passed all ten replays for each story, with 39 supplied methods for Zork I and 64 for Suspended. The guided short cases reached their local goals and retained one and zero full-game milestones respectively. Those cases measure navigation with four supplied commands per story.

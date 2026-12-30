# Guided command search

`--guided` extends [discovery](discovery.md) with a preferred search and a recovery pass. It takes a finite command list, a goal and a depth bound. It requires no story sidecar or manually ordered subgoals. The default policy remains exact.

```sh
tests/fixtures.sh
solver=target/release/invisisolver
"$solver" target/deadline.z3 VICTORY 3 1 --guided rush wait ring east read tune seal
"$solver" --evaluate tests/study-navigation.json guided >target/navigation.json
jq '.cases[] | [.case.name, .result.executed, .result.levels]' target/navigation.json
```

## Selecting representatives

Each level starts from exact VM snapshots. Discovery records the bytes read before the first write by each command. Guided search also records the last memory operand read directly by a branch instruction and words that decrease after a positive read. It keeps the intersection of these observations with each probe's original inputs, accumulating evidence across levels. This leaves out many transient parser writes. Indirect dependencies through the evaluation stack can escape detection.

After exact deduplication, compare peers at the same depth using the object entries, first global, observed inputs described above and identified timer, callback and protection words. The VM comparison retains control state, locals, stack and random generator. Expand the first member of each group in command order. Rebuild the projection at each depth as more evidence arrives.

## Protective actions

A probe can expose a countdown by spending several ticks at once. Look for a positive word read and subsequently cleared, a packed routine address read before a call to that routine, and a direct word test inside it. Check the timer, routine slot and failed test against the starting snapshot. A death banner or non-winning quit makes these observations candidates for an impending loss. A silent quit alone does not identify player death.

Inspect surviving sibling snapshots for a change to the tested value with the same callback pending. Prefer these interventions for the earliest countdown with an available intervention. Recheck the pending record and guard at each new prompt. The VM executes every chosen command. An opposite branch on a later successful firing provides further evidence. The evaluator replays a winning route from startup and rejects deaths at every step.

In the [airlock](../tests/deadline.inf), `rush` consumes two ticks and exposes a fatal callback. Trying `seal` on a separate fork changes its guard with one tick remaining. The callback fires during `east`, the player survives and `ring` wins. The silent variant ends without printing the banner.

This inference can miss nested calls, counters held in locals and guards computed through several instructions. A timer and a later call can also be unrelated. For static analysis of queues and multi-step protective requirements see [planning from recovered IR](zil.md#move-budgets-for-fatal-callbacks).

## Recovery

If the preferred pass misses after deferring work, restart from the initial snapshot with exact breadth-first search. This pass retains the ban on observed deaths and the original goal constraints. It ignores the grouping, callback preferences and discovery's idle and retry filters. Both passes share the command budget and depth bound. Cache transitions by exact parent snapshot and command index before any idle filtering. The cache holds at most `--states` entries in addition to the ordinary state store. Beyond that limit a missing transition can require another probe.

The [history fixture](../tests/history.inf) stores two possible answers in an array, keeping the room and prompt locals identical. The same test command accepts either answer for one target and only the second for another. The first target needs one representative. The second triggers recovery. A [local variable](../tests/deadline.inf) can also hold progress that discovery treated as idle.

A preferred hit stops the search. It can be longer than an exact solution. With a small budget the preferred pass can also leave too little work for recovery. Keep this policy experimental.

## Accounting

Each evaluator row in `levels` covers one depth of one pass. Depth starts at one again when `fallback` becomes true.

- `executed` counts new VM probes. `reused` counts cached outcomes. Their sum equals `fresh + duplicates + hits + deaths + idle + ended`. A cached dead end counts as ended.
- `fresh` counts new exact candidates after the pass's action filters. At a completed expansion the next frontier has `fresh − grouped − postponed` states. The terminal batch counts fresh candidates without selecting representatives.
- `hazards` counts new candidate loss conditions. `protections` lists candidate command indices, callback and word addresses and remaining ticks. `survived` counts observations of the opposite branch without a detected loss.
- `turns` counts actual probes through the hit, including the preferred pass when recovery finds the solution. Replay is separate.

## Development measurements

Reproduce the comparisons with fresh [Stoneburner](stoneburner.md) directories after building the release solver and fixtures. Keep the evidence private.

```sh
for suite in study study-stories study-discovery study-navigation study-history; do
    for policy in exact discovery; do
        out="target/compare-$policy-$suite"
        python tools/study.py "$out" "tests/$suite.json" "$policy" guided --protect-work >"$out.json" || exit 1
    done
done
```

The table counts VM probes, including the unused part of a success batch. Each attainable target replayed at the exact route length. Related cases share a story and do not count as independent confirmation.

| Case | Exact | Discovery | Guided | Guided recovery |
| --- | ---: | ---: | ---: | --- |
| Timed switches | 186 | 27 | 27 | No |
| Clock | 8 | 8 | 8 | No |
| Signal | 12 | 6 | 6 | No |
| Zork I house | 280 | 280 | 244 | No |
| Suspended navigation | 20 | 20 | 20 | No |
| Tower | 182 | 16 | 16 | No |
| Airlock death | 161 | 52 | 37 | No |
| Airlock silent ending | 161 | 52 | 37 | No |
| Local signal | 49 | 27, missed | 49 | Yes |
| Local signal with two commands | 6 | 2, missed | 6 | Yes |
| Divergent histories | 12 | 9 | 9 | Yes |
| Agreeing histories | 12 | 9 | 6 | No |
| Unreachable tower census | 182 | 16 | 161 | Yes |

On the six original attainable goals, guided search used 321 probes, discovery 357 and exact search 688. Zork I grouped one candidate at depth two and eight at depth three. That saved 36 probes. Its final batch still produced 141 fresh alternatives, and Suspended produced 15. One further turn with four commands would offer up to 624 probes from those states. These are bounded openings. Full-game branching and time savings remain unmeasured.

The unreachable census illustrates the cost of checking deferred branches. Recovery reused 16 transitions and ran 145 additional probes. Stoneburner treats work on a shared miss as neutral. The next experiment should measure which live inputs distinguish the remaining same-room states, then test whether reading those inputs actually changes a branch before merging any more histories.

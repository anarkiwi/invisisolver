# Discovering subgoals by trying commands

Use `--discovery` for experimental [literal search](search.md). Supply a terminal goal and a finite command list. No intermediate goals, walkthrough, object IDs or IR are needed. Command generation is separate. The [parser](parser.md) can suggest inputs, but a single prompt can omit commands needed later.

```sh
tests/fixtures.sh
solver=target/release/invisisolver
"$solver" target/discovery.z3 VICTORY 5 1 --discovery look wait ring cross wear take open
"$solver" --evaluate tests/study-discovery.json discovery >target/discovery.json
jq '.cases[] | {name: .case.name, levels: .result.levels, links: .result.resolutions}' target/discovery.json
```

## Retry conditions

1. Try commands in breadth-first order. For each command record the bytes it reads before overwriting them. A word read after a partial write still depends on the untouched byte.
2. Reject the [death banner](zil.md#avoiding-player-death) before accepting a goal, even at a new line prompt. Distinguish other non-winning ends and key requests. A normal winning end can satisfy the goal.
3. Treat a return to the same input instruction with no persistent memory effect as idle. Ignore line and token writes made while resuming input. Once every opening command has run, also exclude bytes overwritten before any read on every probe so far. This intersection shrinks when later probes contradict it. A random draw or memory reset prevents idle pruning.
4. On each surviving branch, defer the idle, fatal and other unsuccessful terminal commands. Retry one when a command changes a byte it depended on. Carry unchanged conditions through subsequent turns. Invalidate them on a new prompt address, random draw or reset. Keep trying productive commands and compare surviving snapshots with the exact key.
5. Reconstruct the route in input order. The suite evaluator replays every hit in a fresh VM and checks for death on each turn. Its `resolutions` list pairs adjacent commands on this route where a producer changed an input of a previously blocked consumer. Both fields index the case's command list from zero. Each change is an address, old byte and new byte. A link is evidence for a candidate subgoal. Multiple changes can be correlated.

In the [tower fixture](../tests/discovery.inf), the search discovers that opening the locker enables taking the mask, carrying the mask enables wearing it, wearing it makes crossing survivable, and arrival enables ringing the bell. The search observes one fatal crossing and skips two more before the mask changes. It can then use the same crossing command safely.

This is an incomplete policy. Locals, the evaluation stack, parser history, input buffers, delayed effects and unobserved paths can invalidate an inferred condition. Removing a byte from the scratch set does not reopen pruned branches. Exact deduplication can retain just one of two histories with different deferred actions. Only the recognized banner identifies death. Silent losses and other messages need additional evidence, for example [declared exclusions](goals.md). A solution requiring death is outside this policy. Keep `exact` as the control.

## Measuring the frontier

Each evaluator result includes one `levels` row per attempted depth, including the final batch. For a row with a vocabulary of size K,

- `frontier × K − skipped` gives eligible command slots. Subtract `executed` for eligible slots left untested at a budget or goal stop. `skipped_deaths` is part of `skipped`.
- `executed = deaths + idle + ended + hits + duplicates + fresh`. Discovery and the first guided pass separate deaths and idle responses. See [guided accounting](guided.md#accounting) for cached probes. Other policies classify them by their ordinary effect.
- `fresh` counts new, non-winning line states under the policy's key. It includes states at the depth bound and in the hit batch. `fresh × K` is an upper bound on slots for one further level from these states. It excludes any untested branches. `unchanged_world` counts fresh states whose object entries and first global match the parent.
- `turns` counts probes through the first hit in command order. `executed` includes the rest of its batch. Neither counts fresh replay. Tracing adds CPU and memory cost per probe.

## Development measurements

Use fresh private directories for the [Stoneburner](stoneburner.md) runs. Keep stories and evidence private.

```sh
for suite in study study-stories study-discovery; do
    python tools/study.py "target/discovery-$suite" "tests/$suite.json" exact discovery world --protect-work >"target/discovery-$suite.json" || exit 1
done
```

All six attainable goals replayed at the same lengths under exact and discovery. The census uses the tower story with an unreachable target to force exploration through the depth bound. It contributes no independent solve. The work columns count VM probes and the last column gives the number of fresh discovery states after each depth.

| Case | Depth bound | Route length | Exact | Discovery | Fresh by depth |
| --- | ---: | ---: | ---: | ---: | --- |
| Tower | 5 | 5 | 182 | 16 | 1, 1, 1, 1, 0 |
| Tower census | 5 | — | 182 | 16 | 1, 1, 1, 1, 0 |
| Timed switches | 6 | 6 | 186 | 27 | 2, 2, 1, 1, 2, 0 |
| Clock | 8 | 8 | 8 | 8 | 1, 1, 1, 1, 1, 1, 1, 0 |
| Signal | 2 | 2 | 12 | 6 | 1, 0 |
| Zork I house | 4 | 4 | 280 | 280 | 4, 15, 50, 149 |
| Suspended navigation | 2 | 2 | 20 | 20 | 4, 15 |

Seven commands to depth five give 19,607 nonempty command sequences. Exact deduplication alone cuts the tower census to 182 probes with five fresh states at the bound. Discovery leaves five prompts to expand including the start. Of 35 possible probes at those prompts, 19 are deferred, including two fatal repeats. The remaining 16 produce four new states, ten idle responses, one death and one ordinary end.

The two story cases have 149 and 15 fresh alternatives in their last batches. Continuing those branches for one more turn with the same four commands would offer up to 596 and 60 additional probes. These counts describe bounded openings. They cannot estimate a full game's search space. Discovery tied the exact control on these cases and remains experimental.

## Further pruning

[Guided search](guided.md) implements a first pass over these experiments and measures recovery when the projection is incomplete.

1. **Group navigation states with a fallback.** The `world` key reduced the house case to 176 probes and 60 fresh alternatives at depth four. It also lost all three compiled puzzles at the first level. Try one representative per object table and room first. Split groups on differences in observed inputs, pending callbacks, locals and random state. Keep the other exact snapshots for a second pass. Compare work and route length at identical bounds.
2. **Separate parser writes from puzzle effects.** In the house case every fresh state changed the object table or first global. Identify which changes are read by movement, puzzle or hazard branches. Test pairs of same-room snapshots with identical commands before suppressing a difference. Keep any difference that changes an outcome, including timer and inventory changes.
3. **Check hazards before committing to a detour.** Use [fatal callback guards and move budgets](zil.md#move-budgets-for-fatal-callbacks) to prioritize protective actions. Verify the intervention on a fork and recheck after each intervening command. Include silent losses and delayed deaths as separate tests before expanding the detector.

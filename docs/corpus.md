# Evaluating planning across Infocom stories

Use Zork I, Planetfall and Suspended for development. Report each result separately. To test transfer, vary the author, setting and kind of goal independently where the catalog allows it.

## Sampling frame

The [catalog](infocom.md) contains 27 V3 images. Exclude two Mini-Zorks, the sampler and the exploratory Hypochondriac image. This leaves 23 full titles with pinned targets. Zork I is pinned separately in `tests/fixtures.sh` and has its own [victory evaluator](victory.md). Keep later formats in compatibility testing until the VM supports them.

The [panel manifest](../tests/infocom.panels.json) assigns each of the 23 titles to a group using overlapping [design credits](https://groups.google.com/g/rec.games.int-fiction/c/iKis6nWuttU). Group names identify collaborators across titles. Select at most one representative per group across all panels. Count Zork I against the Blank and Lebling group. Also exclude sequels and [Zork-related settings](https://www.mobygames.com/group/37/zork-universe/) from transfer and reserve, including Enchanter, Sorcerer, Spellbreaker and conservatively Wishbringer. Keep the other titles available for compatibility and regression work. Never substitute a more favorable result from the same group.

## Selection

| Use | Story | Planning question |
|---|---|---|
| Current target | Zork I | Can the planner compose prerequisites and return objects while preserving future options? |
| Development | Suspended | Can it choose the right actor and coordinate transfers when abilities differ? |
| Development | Planetfall | Can it distinguish necessary waiting from wasted turns in a timed sequence? |
| Transfer | [Hollywood Hijinx](https://www.infocom-if.org/games/hhjinx/hjinx.html) | Does collection planning survive a different author, setting, deadline and success condition? |
| Transfer | [The Witness](https://www.infocom-if.org/games/witness/witness.html) | Can it acquire evidence and act at the right time when accumulating valuables is irrelevant? |
| Reserve | [Ballyhoo](https://www.mocagh.org/infocom/treasuresinfocom-manual.pdf#page=169) | Can it discover which actions unlock new events in a circus investigation? |
| Reserve | [Plundered Hearts](https://www.infocom-if.org/games/plunderedh/plunderedh.html) | Can it preserve a path to a favorable narrative outcome through encounters with other characters? |

See the [hand-pruned IR studies](ir-panel.md) for assisted full-game results and the amount of ordering retained from each demonstration.

The three development games already have [walkthrough probes](inference.md). The two transfer games distinguish a familiar objective under different authorship from a change of objective. The reserve includes another investigation under a different author and a romance with a different premise. This is a purposive sample. All seven share Infocom technology, and two transfer games cannot estimate performance across interactive fiction.

## Running and interpreting a comparison

The inventory selector runs existing full-game targets for catalog representatives. Run Zork I separately. Without `--panel` the full 41-image inventory remains available.

```sh
fixturecache fetch tests/infocom.toml
FIXTURECACHE_OFFLINE=1 python tools/inventory.py target/dev-inventory --panel development
FIXTURECACHE_OFFLINE=1 python tools/inventory.py target/transfer --panel transfer
```

All titles have appeared in previous inventories. The Witness also informed player detection. The `reserve` selector only filters those public targets. It cannot certify unseen puzzles. Keep new reserve cases private and use the [locked confirmation workflow](stoneburner.md#confirm-a-nomination) when its evaluator supports the capability. Retire cases after inspection. If a transfer failure guides another edit, count that case as development from then on.

Before running a comparison, freeze binary digests, cases, seeds, setup inputs, command order and bounds. For each game include an independently replayable intermediate goal and a longer goal that needs the same capability in context. Keep supplied prefixes separate from fresh starts. Reject cases with the solution embedded in setup. Use a known successful replay to verify reachability and a failing control to check that the predicate can distinguish failure. The existing inventory checks ending targets only. New intermediate cases need their own fixtures and verified predicates.

Report paired solves, regressions and unresolved cases per story. For a summary, average within each story over its fixed cases and seeds, then weight stories equally within each panel. Separate development, transfer and reserve results. Compare route length and executed work only on paired solves. Report timeouts, unsupported commands and crashes explicitly. Score, search depth and room counts help diagnose a single game. They have no common scale across stories.

Run both checked-in Stoneburner suites with protected work for search changes. Keep native tests for generated actions, prompts and replay. A hit on a print address requires independent verification of the intended outcome.

## Native subgoal comparison

[The native harness](../tests/subgoals.sh) compares `--causal` and experimental `--subgoals` with the same generator per game, dfrotz seed 1, two workers, a 1,000-state graph limit and fixed depths. Use the [development environment](stoneburner.md) with Python and fixturecache on the path. Prepare the three development stories with `tests/fixtures.sh` and cache the transfer pins with `fixturecache fetch tests/infocom.toml`. Both arguments can name the same release executable for a policy comparison.

```sh
solver=target/release/invisisolver
FIXTURECACHE_OFFLINE=1 tests/subgoals.sh "$solver" "$solver" target/subgoals
```

| Story | Intermediate goal | Joint goal | Depths |
|---|---|---|---|
| Zork I | Take the leaflet | Retrieve the garlic and return to the starting room | 2, 10 |
| Planetfall | Carry the ID card | Carry it on Deck Eight | 1, 3 |
| Suspended | Poet holds tres | Poet holds tres while Sensa holds quart | 3, 6 |
| Hollywood Hijinx | Carry the business card | Carry both items from the same mailbox | 3, 4 |
| The Witness | Leave the telegram on the front porch | Leave it there and finish in the front yard | 3, 5 |

The harness records hashes, invocations, solver output and a TSV summary in a fresh private directory. It replays successful routes with zero additional actions allowed. Replacing the final input with `look` must fail the goal at the same command count. A budget stop has no final execution count. Report guided and fallback solves separately. The two Stoneburner suites cover literal-command regressions separately.

These are short object and navigation cases. They do not measure investigation quality, survival or full endings. The Hollywood Hijinx cases exposed the need for computed exits and now count as development cases. The two reserve stories were excluded.

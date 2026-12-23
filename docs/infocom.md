# Infocom solver inventory

See [planning evaluation panels](corpus.md) for representative titles, exclusion rules and transfer checks.

[The Obsessively Complete Infocom Catalog](https://eblong.com/infocom/) supplies one compiled story per title, excluding [Zork I](victory.md). The [fixture manifest](../tests/infocom.toml) pins the recommended releases where marked and the PC compilation releases for the four commercial V6 games. It also covers Mini-Zork I and II, the Zork Zero demo, the three-game sampler, Hypochondriac, The Abyss and Restaurant. The scope excludes alternate builds, tools, interpreter tests, non-Z-machine software and source-only projects such as Checkpoint. The V6 pins contain story code only.

## Reproduce

Build the release solver and install the [Python dependencies](stoneburner.md). Work from the project root. Use a fresh private directory for each run.

```sh
fixturecache fetch tests/infocom.toml
fixturecache verify tests/infocom.toml
FIXTURECACHE_OFFLINE=1 python tools/inventory.py target/catalog
jq -c '{name,version,goal,attempts}' target/catalog/results.jsonl
```

Use `fixturecache prime tests/infocom.toml --from-dir PATH` to seed the cache from local copies. Keep the cache, story files and logs private. CI runs the adapter offline with a compiled test story.

The plan records executable and story SHA-256 values, targets, command order, setup inputs and limits. Each V3 search runs at seed 1 with dfrotz randomness, two workers, 256 moves, 50,000 retained states and a 180-second process timeout. Both novelty widths use the same supplemental commands. Suspended uses the actor generator. Other games use the exploration generator. A failure before the first batch triggers a separate attempt with only the 30 literal commands. The results retain both outcomes. Depth is the last attempted level and executed work includes the final batch. The state count is sampled before processing that batch.

The [targets](../tests/infocom.json) identify ending branches by the hexadecimal address of a print instruction in the pinned binary, except for a shared string in Mini-Zork I. They were selected from ZIL and checked against ZTools disassembly. Recheck them before changing pins. An address hit is a candidate for independent replay. Alternate endings can be missed. Deadline, The Witness, Suspect, Planetfall and Plundered Hearts target favorable outcomes. Infidel targets its canonical treasure ending. Moonmist targets the wrap-up prompt. The sampler tests its Zork excerpt. Seastalker receives a name and confirmation, and the sampler receives menu inputs. No puzzle solutions are supplied.

A null goal indicates a compatibility probe. The impossible address `@ffffffff` lets Hypochondriac exercise search without implying a known ending. The native version check rejects later formats before search. This inventory tests capabilities outside the paired literal-command evaluator. It does not nominate a policy.

## Decoder and VM recheck

A width-one rerun against the original manifest and limits reached generated search on all 27 V3 stories. No literal fallback was needed. The sampler excerpt still completed, and no full-game target fired. The [decoder](extraction.md#grammar-and-dispatch) handles the unbound verb slot in Suspect and the compact Mini-Zork records. The [noun detector](forks.md) accepts mixed vocabulary lists. This also corrects Infidel, where a second field on a single object passed the old noun test. The Witness and Mini-Zork II use the live destination global of a pickup to identify the player.

Mini-Zork II's carousel tries to write beyond dynamic memory. The interpreter reports the invalid store at PC `0x3511` before mutation. Both the width-two literal reproducer and width-one generated search stop on this story fault. The story bytes are unchanged. Run the cached generator and carousel regression tests after priming the cache.

```sh
pytest -q tools/test_inventory.py -k cached
```

## Original development findings

The run on solver revision `3fc1b4b` verified all 41 downloads. Of 27 V3 stories, 25 had full-game ending targets, one had an excerpt target and one was exploratory. No full-game target fired. The sampler reached its Zork I excerpt ending in 13 solver inputs after menu setup. Independent dfrotz 2.54 replay confirmed completion. A prior pass without a menu selection exhausted at depth two. Supplying the name and confirmation also let Seastalker progress past its first input. Adding `stand` to the common commands allowed Infidel to leave the cot.

### V3 searches

The table shows the deepest attempted input at each width. The final column gives width-two probes through the last logged batch. Unmarked numeric results exhausted the frontier. A timeout or panic gives a lower bound on work. The second width is skipped after a hit.

| Story | Generator or reason for literal fallback | Width 1 | Width 2 | Width 2 probes |
|---|---|---:|---:|---:|
| Zork II | ambiguous ZIL noun property | 10 | 48 | 286,320 |
| Deadline | ambiguous ZIL noun property | 15 | 54 | 126,390 |
| Zork III | explore | 13 | 39 | 1,502,868 |
| Starcross | ambiguous ZIL noun property | 5 | 11 | 1,830 |
| Suspended | actors | 14 | 12 timeout | 1,545,341 |
| The Witness | ambiguous ZIL noun property | 6 | 13 | 1,830 |
| Planetfall | ambiguous ZIL noun property | 4 | 7 | 1,260 |
| Enchanter | explore | 8 | 22 | 191,156 |
| Infidel | explore | 10 | 20 | 120,370 |
| Sorcerer | ambiguous ZIL noun property | 8 | 22 | 50,190 |
| Seastalker | ambiguous ZIL noun property | 5 | 10 | 3,120 |
| Cutthroats | ambiguous ZIL noun property | 17 | 42 | 436,140 |
| The Hitchhiker’s Guide to the Galaxy | ambiguous ZIL noun property | 3 | 4 | 210 |
| Suspect | invalid syntax pointer | 20 | 23 timeout | 724,806 |
| Wishbringer | ambiguous ZIL noun property | 6 | 9 | 1,140 |
| Spellbreaker | explore | 3 | 11 | 1,746 |
| Ballyhoo | ambiguous ZIL noun property | 7 | 16 | 9,720 |
| Leather Goddesses of Phobos | explore | 5 | 30 timeout | 1,303,572 |
| Moonmist | explore | 4 | 5 | 6,911 |
| Hollywood Hijinx | explore | 15 | 34 | 471,076 |
| Stationfall | explore | 8 | 17 | 46,552 |
| The Lurking Horror | explore | 10 | 45 | 540,202 |
| Plundered Hearts | explore | 7 | 8 | 3,968 |
| Mini-Zork I | invalid syntax record length | 15 | 26 | 53,370 |
| Mini-Zork II | invalid syntax record length | 7 | 6 panic | 1,036 |
| Sampler (Zork I) | explore | 13 hit | — | — |
| Hypochondriac | explore | 4 | 8 | 4,229 |

The first shared blocker is noun detection. In eleven games, `Grammar::parse` cannot establish exactly one property whose values are all dictionary noun addresses. Suspect fails syntax pointer validation, and both Mini-Zorks fail syntax record length validation. These fourteen games therefore searched a restricted vocabulary. Their results cannot establish how well novelty would work with full command generation.

The remaining V3 searches show a separate limitation. Width two explores more combinations but can spend millions of probes before reaching a later input. Suspended, Suspect and Leather Goddesses timed out. Mini-Zork II's literal width-two search triggered a VM buffer bounds panic at depth six. Reproduce with the pinned story and the literal command list in `tools/inventory.py`. The underlying cause is unresolved.

### Later formats

All fourteen later stories failed the solver's V3 check. Independent dfrotz startup probes loaded all fourteen. Those probes do not test gameplay or validate V6 graphics.

| Format | Stories |
|---|---|
| V4 | A Mind Forever Voyaging, Trinity, Bureaucracy, Nord and Bert |
| V5 | Beyond Zork, Border Zone, Sherlock |
| V6 | Zork Zero, Shogun, Journey, Arthur, Zork Zero demo, The Abyss, Restaurant at the End of the Universe |

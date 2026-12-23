# Searching backward from the Zork I ending

Build the release binary and fetch the fixtures as described in the README. The final argument sets the maximum number of retained search nodes. Omit it to produce just the backward analysis.

```sh
solver=target/release/invisisolver
RAYON_NUM_THREADS=12 "$solver" target/zork1.z3 --victory 'Inside the Barrow' 50000 >target/victory.json
```

Read `search.won` to distinguish a completed route from a partial result. A successful process exit means the report was generated. The following command replays a partial route independently with dfrotz 2.54.

```sh
{
  jq -r '.search.commands[]' target/victory.json
  printf 'score\nquit\ny\n'
} | /usr/games/dfrotz -m -p -s 1 target/zork1.z3
```

## Backward analysis

The input is the trusted Zork I release 119 serial 880429 story file and a unique substring of the inline ending. The ZIL source is useful for checking the results. The solver reads the binary at runtime.

1. Decode grammar actions, preactions, object handlers and direct calls. Locate the instruction printing the ending and its owning room.
2. Find conditional exits into that room. Trace the flag they test to its literal nonzero assignment. Removing each branch edge in the routine identifies the edges required to reach the write. The resulting conditions include score equality and a previously unset flag.
3. Test entrances from the opening room before and after setting the flag in a private snapshot. Enumerate directions that print the ending in that snapshot. These `conditional_suffixes` only validate the last two commands.
4. Reconcile the threshold with the initial score sources. Inspect direct object insertions, attribute clears and writes to exit flags. Recover mandatory tests at these instructions and bind action IDs to grammar forms. For example, the flag for the descent from the Dome Room has a writer in the rope handler guarded by a tie action and a railing argument. The scarab handler depends on the sand action, shovel and dig counter.

The report gives byte PCs, disassembly and the required truth value of each test. A required test applies to a particular instruction within its routine. Alternative producers, indirect calls and the caller's conditions can change the overall requirements. An insertion or attribute clear can also be harmful. The `producers` array lists candidates.

## Score budget

| Source | Points available |
|---|---:|
| First acquisition of 19 treasures | 143 |
| Intact treasures in the trophy case | 129 |
| Four room visits | 65 |
| Lit shaft room | 13 |
| **Total** | **350** |

The [score routine](https://github.com/historicalsource/zork1/blob/97b7b3d68c075dd9af7da499c3e9690ada3471fd/gverbs.zil#L1851-L1870) sets the flag at exactly 350. The [case routine](https://github.com/historicalsource/zork1/blob/97b7b3d68c075dd9af7da499c3e9690ada3471fd/1actions.zil#L477-L503) recomputes deposit credit. Removing an item can temporarily reduce displayed score. The search rejects losses of cumulative base points, including death. Broken variants share vocabulary with intact treasures and count as alternatives.

## Search and limits

The search starts from a fresh VM using dfrotz seed 1. It uses the generated exploration commands plus candidate actions recovered from the backward analysis, including room-specific commands with no objects. It prioritizes undamaged states, current score and deposit count. Width-one novelty is evaluated separately across treasure and equipment contexts, unclaimed points, exit flags, selected object parents and checked counters. The solver replays the best observed route with the original initial state.

For the fixture above, dfrotz confirmed 160 points in 104 moves with six treasures deposited. This is a partial route. Width-one pruning can lose necessary combinations. Some preconditions involve indirect calls, special parser input, combat, timers or actions beyond the generated vocabulary. The release-specific assumptions include object property numbers, parser variable numbers, the shaft bonus global and the opening room being adjacent to the ending. The search has no guarantee across random seeds.

## Diagnosing a miss

The [Stoneburner triage workflow](stoneburner.md#triage-a-missed-zork-i-ending) compares the same generated search at different state limits. With seed 1 the 5,000-state run reached 100 points, three deposits and 69 distinct retained rooms. The 50,000-state run reached 160 points, six deposits and 78 rooms. Both stopped at the state limit. The larger run improved for the last time at ordered probe 560,212 and spent another 952,625 probes without improving. Width-one novelty rejected 1,457,467 of 1,512,837 ordered probes. Rejections can include commands with no useful effect.

The native test `victory::tests::loud_room_action_gap` isolates a missing action. At a reachable Loud Room prompt, `get bar` leaves the platinum bar outside the inventory. Entering `echo` first allows the pickup. The exploration commands and backward rules omit that input. The quiet state passes a width-one check seeded with the loud prompt in the same rule context. This demonstrates a gap before pruning on one route. Other ways to collect the bar and the effect of a full novelty history remain open.

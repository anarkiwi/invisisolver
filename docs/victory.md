# Searching backward from the Zork I ending

This experiment tests fresh search using a story and ending text. For the demonstration-assisted win, see the [IR panel](ir-panel.md).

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

## Special input prompts

The Loud Room reads commands in its own loop. The ordinary grammar omits the word that quiets the room. The victory report maps each matching `sread` instruction address to candidate commands in `prompt_words`. For a required equality guarding a treasure or exit effect, the analyzer follows the local variable back through dominating instructions to a first-word load from the same parse buffer. It resolves literal addresses through the story dictionary. This recovers `echo` from the guard on the platinum bar's attribute change.

Use the following command to search from a seed-1 access prefix. The prefix drops the sword after combat to leave capacity for the Studio chimney. The solver chooses the remaining commands and checks the bar's parent during replay.

```sh
target/release/invisisolver target/zork1.z3 'in=platinum bar:trophy case' 13 1 \
  --frotz --iw1 --explore --from=tests/loud.txt --prompt-words='Inside the Barrow'
```

The generator offers the recovered word only at the matching prompt. The analysis handles local comparisons within a routine. Conditional overwrites can give spurious candidates, and indirect comparisons or multiword responses can escape detection. The VM checks the effect of each command.

The experimental Cargo feature enables these words in the full victory search. The default victory search keeps its original command order.

```sh
cargo build --locked --release --features prompt-words
RAYON_NUM_THREADS=2 target/release/invisisolver target/zork1.z3 \
  --victory 'Inside the Barrow' 50000 >target/prompt-victory.json
```

Run the independent replay regression with two workers.

```sh
RAYON_NUM_THREADS=2 cargo test --release --locked --features prompt-words \
  frotz::tests::victory_prefix -- --ignored
```

The test starts from a fresh VM and searches for the ending. It sends the best route to dfrotz, checks the reported score and inspects the trophy case for the platinum bar. A successful test establishes a partial route. Only `search.won` establishes victory.

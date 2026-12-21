# From winning schedules to observed state graphs

Use a trusted V3 binary and a solution with one input per line. The final command must be the first to reach the specified goal. The supplied story and seed fix the VM and random stream. Follow the [walkthrough build instructions](refinement.md).

```sh
RAYON_NUM_THREADS=2 tests/fuzz.sh
cd target/oracle
../release/invisisolver ../suspended.z3 --fuzz 'You successfully completed your task' win1 >report.json
jq '.outcomes, .graph.fields, .retries' report.json
jq '(.swaps | map(.[0:2]) | index([69,70])) as $i | .chains[$i]' report.json
```

The reproduction script runs the completion and top-rank goals separately. It checks completion and all winning retries against dfrotz, compares the exact set of rank-one swaps with dfrotz rankings, writes sorted replay outcomes and generates an interactive `target/oracle/schedules.html`. Open the HTML locally. The pinned external guide and its adapted solution stay in ignored storage.

## Experiment

Swap every pair of distinct inputs. This preserves the action multiset and number of scheduled inputs. It can change parser context, elapsed game time, order validity and RNG consumption. Fork the earliest changed prompt, replay through the fixed suffix, and classify goal hits, other terminations and unfinished scripts separately. For an unfinished run, try appending either displaced input once from the final snapshot.

For each miss, start at the end of the script or at the earlier termination. Compare the aligned turn in the reference solution. Track the command and differing global and attribute bytes read before being overwritten. For a required output byte, include its input value if untouched. Treat changed bytes of the same first read as one edit unit. Leave object links, untyped tables, the call stack and RNG intact.

Transfer candidate units from the winning prompt into the variant. Replay one turn. If that restores the observed target, reduce the edits by delta debugging until removing any single remaining unit spoils this repair. Test the reverse transfer as well. If a repair cannot be established at the endpoint, try to disrupt the original with variant values. The next local target is equality to the reference values of the selected bytes. Work backward over value changes until the explanation reaches an input, cannot separate the cases, or reaches the first swap. This is a chain of local tests. It does not prove a unique cause, identify all prerequisites, or guarantee that an edited state is reachable. A failed synthetic execution is inconclusive. No diagnostic state is used for the actual schedule or graph replays.

## Reading the JSON

- `swaps` lists one-based input positions, result and number of executed commands. `retries` lists two positions and the original input index to append for a verified win.
- `chains[k]` explains the corresponding miss from the last turn backward. Winning schedules have null chains. `bytes` lists decimal address, reference value and variant value. `last_change` identifies the latest observed turn changing that byte on each path. Null means the initial value persisted. `requires` lists downstream bytes under test. `restores` and `breaks` describe the two intervention directions. The first differing branch records the branch PC and next PC on the recipient and edited runs. Earlier control flow can also differ.
- `graph.fields` orders the selected bytes. Global indices start at zero. Object labels attr0 through attr3 denote attribute bytes. `graph.nodes` gives their observed values. IDs 0 and 1 denote goal hit and other termination. An unfinished path ends on a real prompt.
- `graph.paths[0]` is the original. Path k+1 corresponds to swap k. `graph.edges` contains source node, command index, destination node and traversal counts on winning, other terminal and unfinished runs. Equal command strings share their first index. These counts include the common prefixes. They are observations under this mutation distribution, not success probabilities. Different full VM states can share a node. Treat paths assembled across runs as proposals requiring fresh replay.

For a script of length n there are at most n(n−1)/2 swaps and O(n³) ordinary turns. Intervention cost depends on the changing fields and chain depth. Use a milestone prefix for very long solutions.

## Graph construction

During a legal swap run the fuzzer records changes to global and object attribute bytes between successive prompts. After the intervention pass selects the fields to explain, each path starts with the original node IDs through the first swapped prompt. Applying the recorded changes to the selected columns reconstructs the rest of the path. Memory use scales with replayed turns and recorded byte changes. A regression test compares each projected node against an independent VM replay of the timed fixture.

To benchmark an existing build, run the following after `tests/walkthroughs.sh 1`. Use the same worker count, seed and input when comparing reports.

```sh
time RAYON_NUM_THREADS=2 target/release/invisisolver target/suspended.z3 \
    --fuzz 'You successfully completed your task' target/oracle/win1 1 >target/fuzz.json
```

## Suspended, release 8, seed 1

The 71-input [adapted walkthrough](inference.md#published-routes) yielded 2,479 non-identical swaps. There were 153 other wins and 2,326 unfinished schedules. All were checked in dfrotz. Waiting for up to another script length after each unfinished schedule led to death in all 2,326 cases. Retrying one displaced order instead produced 32 additional wins. No loss was established as unavoidable.

The completion graph contained 507 distinct prompt projections using ten byte positions and 7,704 distinct command-labelled edges. Its two additional nodes represent goal hit and other termination. At the last input, a diagnostic transfer changed the result in both directions for 2,238 misses. In 2,171 of these the intervention required no command change. Backward tracing encountered an unresolved earlier transition in 2,256 schedules. This limits attribution to local conditions for most failures.

| Swap | Observed consequence |
|---|---|
| 37 and 38 | The two IC installation orders commute on this path and retain rank 1. |
| 70 and 71 | Reversing the two correct reset orders still gives rank 1. |
| 69 and 70 | The first code arrives before the cable repair. The final input now registers only one accepted code. Repeating the original order 70 wins. |
| 10 and 68 | Completion succeeds with rank 7. Current casualties rise from 8,000 to 868,000. |

For 69 and 70, byte 8127 differs by bit 3 after the cable step. Just before the final order, the original has value 8 at byte 818 on the BLE object and 1 at byte 8079 in global 151. The swap has zeros at both. Transferring both bytes restores completion on the next command. Transferring them in the other direction spoils it. Removing either change from the repair fails. The observed branch at 0xd4e6 takes a different successor.

All six lowest-rank wins moved the weather dial order at step 10. The separate rank experiment shows the final ranking transition for the 10 and 68 swap changes in both directions when transferring the word at 8108 and byte 8147 together. The word takes values 8 and 868, consistent with the displayed current casualty counts in thousands. These are observed values for this release.

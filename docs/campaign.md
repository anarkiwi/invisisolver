# Generic solver campaign

The target is a fresh, successful replay of the full victory oracle for both catalog releases. The experimental destination planner can use recovered IR, VM observations and the checked-in oracle. Keep scripts, puzzle domains and previous solution inputs outside the search. Only the incumbent owner decides promotion.

## Repeat an iteration

1. Save a release reference before changes. Freeze story and model hashes, oracles, literal suites, seeds, command order and bounds in private storage. Follow [Stoneburner](stoneburner.md) for protected comparisons of the same policy across builds.
2. Run [destination comparisons](navigation.md#development-comparison) with each binary at depth 600, seeds 1–3 and 100, 1,000 and 10,000 probes. Use [the progress table](progress.md) to compare saved reports. Inspect replayed milestones, score, safety, pending work, actions per expansion and duplicate fraction separately.
3. Trace the first unresolved dependency or the largest source of repeated work. Use [parser probes](parser.md) and [route diagnostics](navigation.md) to distinguish missing bindings, rejected actions and missing effects. Keep transcripts and evidence private.
4. Implement a general rule with a native reproducer. Review losses and revert ineffective changes. Keep inconclusive improvements experimental. Run tests and CI, integrate the verified revision and update these results before the next iteration.

## Development results

Each row lists the retained milestones at 10,000 probes for the three seeds in order. Scores use the Zork I release's 350-point scale. Suspended's score field does not measure victory. Milestones include intermediate objectives with different costs and do not estimate the fraction of work remaining.

| Revision | Zork I / 48 | Zork I scores | Suspended / 9 | Full wins |
| --- | --- | --- | --- | --- |
| `27911ab` | 32, 30, 21 | 262, 250, 155 | 4, 4, 4 | 0 |
| Actor handoffs and ordering repairs | 35, 30, 21 | 282, 250, 155 | 7, 7, 7 | 0 |
| Actor-relative transport and counters | 37, 30, 21 | 292, 250, 155 | 8, 8, 8 | 0 |
| Guarded arrivals and boarding | 38, 32, 21 | 302, 270, 155 | 8, 8, 8 | 0 |
| Shared cargo and resource controls | 41, 32, 21 | 325, 270, 155 | 8, 8, 8 | 0 |

At 100 and 1,000 probes all revisions retained identical counts and Zork I scores. At 10,000 probes the pending frontier for the handoff and ordering comparison on seed 1 changed from 28,045 to 13,135 commands in Zork I and from 10,054 to 10,215 in Suspended. The new Suspended branches verified the fuse and cable handoffs and access to the secondary channel. Zork I avoided a premature milestone by reversing a flag before entering a room.

## Open investigations

- Suspended retained eight milestones in 113 inputs. A separate check confirmed the exact resource target on all three seeds. The displayed score fell from 31 to zero at 10,000 probes because this field tracks the current penalty. The planner still needs to derive repair prerequisites and the final action from the handlers. Independent VM experiments confirmed a 154-input route can pass the full oracle with seed-dependent final bindings. These diagnostic results are excluded from the search table.
- Zork I now completes the basket deliveries. Investigate portable lighting and the remaining river and buried treasure objectives.
- Measure whether safe reordering, resource tracking or reuse of local plans reduces remaining probes. Test new victory inference on independent cases.

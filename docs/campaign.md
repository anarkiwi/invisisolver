# Generic solver campaign

The target is a fresh, successful replay of the full victory oracle for both catalog releases. The experimental destination planner can use recovered IR, VM observations and the checked-in oracle. Keep scripts, puzzle domains and previous solution inputs outside the search. Only the incumbent owner decides promotion.

## Repeat an iteration

1. Save a release reference before changes. Freeze story and model hashes, oracles, literal suites, seeds, command order and bounds in private storage. Follow [Stoneburner](stoneburner.md) for protected comparisons of the same policy across builds.
2. Run [destination comparisons](navigation.md#development-comparison) with each binary at depth 600, seeds 1–3 and 100, 1,000 and 10,000 probes. Use [the progress table](progress.md) to compare saved reports. Inspect replayed milestones, score, safety, pending work, actions per expansion and duplicate fraction separately.
3. Trace the first unresolved dependency or the largest source of repeated work. Use [parser probes](parser.md) and [route diagnostics](navigation.md) to distinguish missing bindings, rejected actions and missing effects. Keep transcripts and evidence private.
4. Implement a general rule with a native reproducer. Review losses and revert ineffective changes. Keep inconclusive improvements experimental. Run tests and CI, integrate the verified revision and update these results before the next iteration.

## Oracle-guided development results

Each row lists the retained milestones at 10,000 probes for the three seeds in order. Scores use the Zork I release's 350-point scale. Suspended's score field does not measure victory. Milestones include intermediate objectives with different costs and do not estimate the fraction of work remaining.

| Revision | Zork I / 48 | Zork I scores | Suspended / 9 | Full wins |
| --- | --- | --- | --- | --- |
| `27911ab` | 32, 30, 21 | 262, 250, 155 | 4, 4, 4 | 0 |
| Actor handoffs and ordering repairs | 35, 30, 21 | 282, 250, 155 | 7, 7, 7 | 0 |
| Actor-relative transport and counters | 37, 30, 21 | 292, 250, 155 | 8, 8, 8 | 0 |
| Guarded arrivals and boarding | 38, 32, 21 | 302, 270, 155 | 8, 8, 8 | 0 |
| Shared cargo and resource controls | 41, 32, 21 | 325, 270, 155 | 8, 8, 8 | 0 |
| Coordinated repairs and room endings | 48, 32, 21 | 350, 270, 155 | 9, 9, 9 | 4 |

At 100 and 1,000 probes all revisions retained identical counts and Zork I scores. At 10,000 probes the pending frontier for the handoff and ordering comparison on seed 1 changed from 28,045 to 13,135 commands in Zork I and from 10,054 to 10,215 in Suspended. The new Suspended branches verified the fuse and cable handoffs and access to the secondary channel. Zork I avoided a premature milestone by reversing a flag before entering a room.

### Replayed wins with the supplied oracles

| Story | Seeds won | Probes per win | Inputs per win | Pending commands at win |
| --- | --- | ---: | ---: | ---: |
| Zork I | 1 | 4,869 | 535 | 8,519 |
| Suspended | 1, 2, 3 | 5,016 | 149 | 7,255 |

The saved reference binary reproduced all six search verdicts from the selected inputs and seeds. None of the four winning replays triggered a death banner or oracle violation. Zork I search pruned 73 death branches on seed 1. Its winning sequence failed the safety check when replayed unchanged on seeds 2 and 3. The pending count describes commands left in the frontier. It does not estimate all reachable states.

## What the solver receives

The experimental `--destination` search uses the same Rust planner for both games. The checked-in oracle serves two roles. It tells the search which intermediate states to pursue and how some puzzles should proceed. It also judges the inputs on replay. An assisted win establishes that the resulting commands work on the pinned story and seed. The experiment does not establish independent discovery from a victory condition.

| Input | Zork I | Suspended |
| --- | ---: | ---: |
| Named milestones | 48 | 9 |
| Mandatory predecessor declarations | 34 | 5 |
| Preferred predecessor declarations | 20 | 0 |
| Preparation predicates | 12 | 0 |
| Milestones with execution plans | 13 | 0 |
| Execution states | 38 | 0 |

Both runs also use the recovered parser vocabulary, program instructions, object hierarchy and exit graph. The planner derives actions and some intermediate requirements from these structures. A supplied execution state can specify an object, destination and condition to establish before the next state. Search still has to produce the commands, resolve access and ordering conflicts, and verify the result. These are development cases used to design the rules, so success here gives no estimate of performance on unseen games.

## Removing guidance

For each seed, measure the same binary with the same IR, story, victory condition, safety exclusions, depth 600 and 10,000 probes. Use the original oracle and two derived copies. The graph copy removes execution plans, preparation predicates and preferred ordering. The ending-only copy replaces all puzzle milestones with a single condition satisfied at boot because the format requires a nonempty dependency group. This leaves the planner with the final target. Judge this comparison by the final `verdict.win` and absence of violations. The number of required milestones varies across the copies.

```sh
set -eu
umask 077
game=zork1
oracle=tests/oracles/$game.json
jq 'del(.milestones[].execution,.milestones[].strategy_after,.milestones[].before)' \
   "$oracle" > "target/$game-graph.json"
jq '.milestones=[{"id":"boot","reach":{"not":"death"}}] | .require=["boot"]' \
   "$oracle" > "target/$game-end.json"
```

Use each file as the oracle argument in the [destination comparison](navigation.md#development-comparison). Suspended's graph copy is identical to the original.

| Guidance provided to search | Zork I wins | Suspended wins |
| --- | ---: | ---: |
| Victory and safety only | 0/3 | 0/3 |
| Milestones and required dependencies | 0/3 | 3/3 |
| Full checked-in oracle | 1/3 | 3/3 |

Zork I used the full budget on each ending-only run with 654 pending commands. With the milestone graph it retained 19, 14 and 5 milestones. Suspended exhausted the ending-only frontier after 22 probes on each seed. The graph and full-oracle runs each returned a different final binding when the live selectors changed. The experiment removed several kinds of Zork I guidance together, so it cannot isolate which individual hints were necessary.

## Ending-only exploration

The [exploration modes](navigation.md#experimental-exploration) use the ending-only inputs above. The comparison used the same release build, depth 600, seeds 1–3 and a ceiling of 10,000 probes. Each cell gives a per-seed count or the range over seeds.

| Story | Mode | Probes | Rooms visited | Parser bindings | Pending |
|---|---|---:|---:|---:|---:|
| Zork I | `--destination` | 10,000 | 5 | 8 | 654 |
| Zork I | `--explore-once` | 112–119 | 20–24 | 17 | 89–95 |
| Zork I | `--explore` | 10,000 | 20–24 | 17 | 3,803 |
| Suspended | `--destination` | 22 | 14 | 13 | 0 |
| Suspended | `--explore-once` | 407 | 58 | 57 | 300 |
| Suspended | `--explore` | 10,000 | 58 | 89 | 281 |

No run won. Both exploration modes returned eight inputs that replayed to 35 points in Zork I on each seed. Suspended returned an empty replay. The reference binary at `27a15ba` reproduced all selected verdicts. Only the exploration modes use score to break ties in this comparison.

The first pass matched the room counts of the longer exploration runs on each seed. Suspended gained additional parser bindings during retries. An independent clock fixture needs a deferred command to win. These results measure how quickly the solver covers the map. They do not bound the work remaining to win either game.

## Object interactions without intermediate objectives

The [IR 1.5 interaction index](interactions.md) linked 129 of 267 syntax alternatives to 106 of 220 attribute or parent writer instructions in Zork I. In Suspended it linked 74 of 236 alternatives to 56 of 97 writers. These denominators include code outside command handlers. Several forms can reach the same instruction.

The experiment compared `--interact` against `--explore-once` in one build using the ending-only oracle, depth 600 and seeds 1–3. Each row gives the range per seed. Bindings count distinct parser dispatches across the whole search. Confirmed probes count extra interaction attempts with an exact parser match and at least one predicted write verified in the VM. Sites count distinct confirmed instruction addresses.

| Story | Mode | Budget | Executed | Bindings | Confirmed probes / interaction attempts | Sites |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Zork I | First pass | Both | 112–119 | 17 | — | — |
| Zork I | Interact | 1,000 | 1,000 | 363–368 | 304–315 / 875–882 | 20–21 |
| Zork I | Interact | 10,000 | 1,103–1,139 | 364–372 | 344–349 / 985–1,014 | 20–21 |
| Suspended | First pass | Both | 407 | 57 | — | — |
| Suspended | Interact | 1,000 | 1,000 | 143 | 18 / 186 | 2 |
| Suspended | Interact | 10,000 | 10,000 | 2,374 | 2,765 / 7,854 | 18 |

The reference at `13a32f5` reproduced all 24 selected verdicts. No run won. Room counts stayed at 20–24 for Zork I and 58 for Suspended. Zork I reached 39 points on seed 2 with interactions and 35 on the other seeds. The first pass reached 35 on all seeds. Suspended still returned an empty replay. Zork I stopped on novelty at the larger bound. Suspended had 804 unexecuted interaction offers there. A new parser binding can reuse an already observed writer, so counting bindings alone overstates progress toward distinct effects.

## Routing contributors to a winning total

The [aggregate planner](interactions.md#planning-from-a-winning-total) uses recovered child sums in `--interact`. Compare against the same mode at `292c8e8` using the same ending-only conditions, depth 600, seeds 1–3 and budgets of 1,000 and 10,000 probes.

| Zork I | Reference | With contributor routes |
| --- | ---: | ---: |
| Replayed score at either budget | 35–39 | 55 |
| Rooms visited at either budget | 20–24 | 23 |
| Parser bindings at 1,000 probes | 363–368 | 137 |
| Parser bindings at the larger bound | 364–372 | 880 |
| Commands executed at the larger bound | 1,103–1,139 | 5,207 |

The selected 25 inputs reached 44 base points plus 11 for two direct deposits. The reference VM checked the base, the final score, both parents and both property values on all six candidate replays. Score last improved at probe 107. The larger runs stopped on novelty. Concentrating on deposits reduced early parser coverage and cost one room on seed 2. Suspended had no matching sum and returned identical reports to the reference. Neither game won.

## Remaining work

- Find actions that change the base of a recovered sum. Track the live dependencies that can make another contributor reachable.
- Trace why the available Suspended actions run out after the initial resource controls. Generate assignments from the terminal guards when there is no supplied actor destination.
- Test the inferred objectives on independent cases. Keep the destination policy experimental pending confirmation and owner acceptance.

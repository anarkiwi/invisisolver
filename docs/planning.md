# Evaluate planning with human goal oracles

Build the release solver and prepare the V3 fixtures and [Stoneburner environment](stoneburner.md). The [development suite](../tests/study-planning.json) uses Zork I, Planetfall and Suspended.

```sh
umask 077
python tools/study.py target/planning tests/study-planning.json causal subgoals \
    --protect-work >target/planning.json
jq '.arms, .planner' target/planning.json
```

Use `symbolic`, `causal` or `subgoals`. The reference comes first. Run both [literal suites](stoneburner.md) separately for policy changes. Use a fresh directory for each changed plan. The planner adapter supports the existing revision, resume, repair and confirmation options. Keep ledgers, human solutions and replay evidence private.

## Compile an evaluation fixture

Start with an [annotated solution](goal-oracles.md). The following example marks three named goals in demonstration order.

```text
open mailbox
@milestone access state=open(small mailbox)
take leaflet
@milestone leaflet all=access state=carry(leaflet)
close mailbox
@milestone restored all=leaflet state=closed(small mailbox);carry(leaflet)
```

```sh
target/release/invisisolver target/zork1.z3 --goal-oracles \
    tests/oracles/planning/mail.solution 1 >target/mail.json
```

A named milestone selects version 2. Use `@terminal ID PREDICATE` to mark a required ending. Only named checkpoints can be selected for scoring. The standalone `--check-goals` checker requires at least one required assertion. The planner evaluator can select a milestone independently. Add `@actors` before the first command for robot vocabulary. The existing capture and variable syntax works with both versions.

Write dependencies before the predicate. For example, `all=a,b any=c,d` expects both a and b and at least one of c and d. IDs refer to previously demonstrated checkpoints. The compiler probes each earlier named command from its saved prompt by deleting it, replacing it with a wait and swapping it with the next command if the two differ. Each losses list identifies interventions that prevented reaching the later predicate within the remaining demonstrated suffix. Review these lists before declaring prerequisites. Timing, alternative solutions and incidental movement can all affect the results.

The evaluator treats dependencies as diagnostic hypotheses. Separate milestones can be achieved at different times. Use one semicolon-separated state goal to test simultaneous satisfaction, including restoration of conditions invalidated by intervening actions. A different route to the terminal goal earns full credit even if it bypasses every other milestone.

## Freeze cases

Each suite entry pins a name, story, seed, fixture path, target ID, exact goal, generator, kind, depth in moves and budget in graph states. The adapter hashes the fixture and story and fixes two Rayon workers. The native evaluator checks the goal against the fixture and verifies a successful route in a fresh seeded VM. The search receives one predicate and a starting prompt. It receives no dependency graph, human commands, reference lengths or milestone hints. Choose bounds before comparing policies. Bounds derived from demonstrations are development evidence.

| Kind | Start | Success |
|---|---|---|
| local | Verified predecessor prompt | Reach the target with the remaining move allowance |
| milestone | Fresh game | Reach a single named predicate |
| joint | Fresh game | Satisfy the named conjunction at one prompt |
| terminal | Fresh game | Reach the named ending |

Only local cases supply a nonempty `setup` command list. Its SHA-256 over the newline-joined commands must match an earlier named prompt. Replay checks the predecessor and rejects a setup that already achieved the target. Setup moves and verification are excluded from search work. Keep these cases separate from requests for autonomous play.

Use the same generator for both arms. The options are `explore`, `zil` and `actors`. A depth miss can reflect missing vocabulary. A budget miss can reflect the retained state cap or the graph execution limit. Neither proves that the puzzle is unsolvable.

## Read results

The Stoneburner coordinate `solved` applies to each named case. Fresh-start cases protect solves and paired route lengths. With `--protect-work`, the number of actual graph executions is also protected on paired solves. This includes refinement and fallback passes and the final parallel batch. Symbolic reuse adds no VM executions. The peak retained state count is diagnostic. Local cases contribute diagnostic solves and states only. Native evidence keeps their routes and work.

Each arm in `.planner` reports counts by kind and story digest and a mean of within-story solve fractions by kind. Seeds of one story share its weight. The macro averages summarize performance and do not control nomination. A dependency gap is a missed case whose declared prerequisites have successful independent cases in the same fixture and setup. It identifies a composition to investigate. It cannot identify which condition failed during a search.

Use `stoneburner explain` for the paired witnesses and `--repair PARENT CHILD` to schedule a policy when its parent loses a baseline solve. Shared misses need an explicit new experiment. Preserve the [reserve panel](corpus.md) for an independently prepared, private confirmation suite.

## Additional panels

Use the catalog pins for the [transfer suite](../tests/study-planning-transfer.json) from a prepared fixturecache. The benchmark uses the Hollywood Hijinx and The Witness puzzles already examined during planner development. Report them separately as regressions.

```sh
for story in hollywoodhijinx witness; do
    ln -s "$(fixturecache path tests/infocom.toml "$story")" "target/$story.z3"
done
python tools/study.py target/planning-transfer tests/study-planning-transfer.json \
    causal subgoals --protect-work >target/planning-transfer.json
```

The checked-in examples use authored command lists and a goal-only Suspended ending fixture. To regenerate the latter, `bash tests/walkthroughs.sh` downloads the pinned walkthroughs into ignored storage, compiles the solutions, checks the generated commands in dfrotz for Suspended and compares the seed 1 named goal with the checked-in fixture.

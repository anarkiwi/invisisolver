# Evaluate planning with human goal oracles

Build the release solver and prepare the V3 fixtures and [Stoneburner environment](stoneburner.md). The [development suite](../tests/study-planning.json) uses Zork I, Planetfall and Suspended.

```sh
umask 077
python tools/study.py target/planning tests/study-planning.json causal subgoals \
    --protect-work >target/planning.json
jq '.arms, .planner' target/planning.json
```

Use `symbolic`, `causal`, `subgoals`, `semantic` or `temporal`. The reference comes first. Run both [literal suites](stoneburner.md) separately for policy changes. Use a fresh directory for each changed plan. The planner adapter supports the existing revision, resume, repair and confirmation options. Keep ledgers, human solutions and replay evidence private.

Add `--ir-coverage` to a planner comparison to attach [IR diagnostics](ir.md)
to `native.ir_coverage` in the candidate's evidence. Each replay includes boot,
the case setup and the candidate's verified commands. On a miss it covers
only boot and setup. A story digest, turn count or predicted write mismatch
invalidates the comparison. Coverage counts do not rank policies. The flag
is frozen for resume.

```sh
python tools/study.py target/ir-study tests/study-planning.json subgoals semantic --protect-work --ir-coverage
jq '.native.ir_coverage' target/ir-study/semantic/evidence.json
```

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

## Isolate the value of intermediate goals

Prepare the transfer stories as above. The [assistance suite](../tests/study-assistance.json) has six joint tasks, two longer walkthrough sections and three seeds of the same full-game ending. The painting and courtyard cases use the final predicate of their walkthrough section. Only the Suspended cases test full victory. The checked-in fixtures suffice for evaluation. To verify them against the original human solutions, run `bash tests/walkthroughs.sh` followed by `bash tests/assistance.sh`. The annotation files select observations from the pinned solutions. The declared dependencies are hypotheses.

```sh
python tools/study.py target/assistance tests/study-assistance.json \
    autonomous milestones dependencies --protect-work >target/assistance.json
jq '.arms, .planner' target/assistance.json
```

Every arm starts fresh and uses the same subgoal planner. The evaluator selects the next predicate as follows.

* `autonomous` requests the final goal immediately.
* `milestones` selects an unseen intermediate predicate. Ties use ascending predicate text, independent of IDs, reference turns, prerequisites and fixture order.
* `dependencies` traces unsatisfied requirements backwards from the final goal. It selects a ready prerequisite using the same tie-break. One observed alternative satisfies an `any` group.

Each successful segment is replayed from boot with the accumulated generated commands. Its last live prompt starts the next segment. The evaluator checks the final predicate at every replayed step, including within a segment. Only false-to-true transitions count as historical achievements. An initially true predicate needs to be lost and restored to earn credit. The final conjunction must hold simultaneously. If no eligible hint succeeds from a prompt, the planner tries the final goal with the remaining budget. The schedule is greedy and does not backtrack over successful segments.

The move horizon, cumulative sum of per-search peak states and one million graph executions are shared across attempts within a case. Replay and fixture compilation do not count as search. The evidence contains the attempted predicates and their work, verified partial commands on failure, and distinct intermediate predicates observed on the committed route. An unsuccessful direct search returns no route. Its empty progress list says nothing about transient search nodes. A solve or a replayed prefix is stronger evidence than a change in the number of explored states.

These experiments are development diagnostics. The unassisted gate stays untested so the coordinator cannot promote a policy using hints. Compare arms on the same case. Ordering effects depend on the supplied graph and tie-break. They do not establish the best possible plan.

### Development comparison

With the checked-in assistance suite and a cumulative 1,000-state limit per case, all three configurations solved five of six short joint tasks. The five paired solves took the same number of moves in each arm. Graph executions summed to 1,246 in autonomous mode and 73 in each assisted mode. The garlic return task accounted for 1,131 of the autonomous executions. The mailbox restoration task needs a command missing from the explore generator. A separate full-grammar control solves it.

| Longer task | Unordered milestones reached | Dependency-guided milestones reached | Next dependency-guided search |
|---|---:|---:|---|
| Zork I painting delivery | 0/6 | 3/6 | Enter the cellar |
| Planetfall escape | 0/6 | 2/6 | Reach the underwater state |
| Suspended, each of three seeds | 2/11 | 2/11 | Get the fuse to Iris |

No arm finished a longer task. The two assisted arms each produced a verified 17-command prefix on every Suspended seed. All three seeds concern one story. The actor generator lacks the demonstrated variable-code input form. Reaching the ending by that route would require additional command generation even with perfect ordering. The study leaves open whether a different schedule or larger budget would reach the missed checkpoints.

## Diagnose a missed transition

Use a verified, annotated solution to isolate two named checkpoints. For example, compare the same mailbox transition under the two action generators.

```sh
for generator in explore zil; do
    RAYON_NUM_THREADS=2 target/release/invisisolver target/zork1.z3 \
        --audit-transition tests/oracles/planning/mail.solution \
        leaflet restored "$generator" 1 1000
done
```

The last two numbers are the seed and retained-state limit. The harness `bash tests/transitions.sh target/transitions` runs the frozen comparisons after `bash tests/walkthroughs.sh` and `bash tests/assistance.sh`. Choose a new ignored directory. Each report contains counts and turn numbers. The private inputs include the walkthroughs and resolved variables.

The evaluator checks the predecessor predicate and verifies that the target first holds within the segment on its final command. It then gives the subgoal planner the predecessor prompt, target predicate and original move allowance. The planner gets no intervening commands. A successful route must replay from boot and each action must belong to the generator at its own live prompt.

The separate vocabulary audit uses the demonstration as a diagnostic oracle. For each demonstrated prompt it enumerates the current generator and counts:

* `generated` is the size of the command list. `literal` records exact presence of the demonstrated input.
* `immediate` counts commands that reach the target in one move.
* `preserving` counts commands that reach it immediately or with the original remaining suffix. A zero rules out every single substitution at this prompt with that continuation. Changing several steps could still work.

For `composed_length`, the audit starts at the predecessor and repeatedly takes the first generated action that preserves the remaining demonstration, preferring an exact match. It regenerates actions after each step. A numeric length certifies a replayed route entirely in the vocabulary. A null result is inconclusive because this pass commits to its choices. Only a planner success counts as independent search. When the audit certifies a route and bounded search misses, investigate search or pruning. When the final prompt has no immediate hit, investigate command coverage at that prompt.

### Cellar horizon reproducer

After preparing the private walkthroughs, run both searches from the same lantern checkpoint. This control varies only the allowed moves. The second audit requires a lit lantern at the destination.

```sh
umask 077
export RAYON_NUM_THREADS=2
solver=target/release/invisisolver
head -n 6 target/oracle/painting >target/oracle/lantern.prefix
for depth in 3 4; do
    "$solver" target/zork1.z3 room=Cellar "$depth" 1 --graph --frotz \
        --states=1000 --explore --subgoals --from=target/oracle/lantern.prefix
done
sed '/^@milestone cellar /s/room=Cellar$/state=on(brass lantern);at(Cellar)/' \
    target/oracle/painting.annotated >target/oracle/lit.annotated
"$solver" target/zork1.z3 --audit-transition target/oracle/lit.annotated \
    lantern cellar explore 1 1000
```

In the development comparison the three-move run entered the cellar in darkness. Both searches fell back to unrestricted generated commands. At depth three the fallback treats nonwinning third moves as horizon edges. At depth four it tries to retain the next layer and exceeds the state limit before finishing the third layer. The separate lit-cellar audit verified a four-move route within the vocabulary even though search exhausted its state budget.

On the Planetfall escape segment, the fixed continuation failed for every generated replacement of the action leaving the webbing. On Suspended, the actor generator had no winning command at the final prompt on any of three seeds. These results identify gaps along the demonstrated solutions. They leave open other routes.

## Timed transitions

The [temporal suite](../tests/study-temporal.json) covers four fresh Planetfall
goals and three local continuations. The arrival predicate requires both
supplies in the pod while the player remains in the web. The water predicate
only requires reaching the room. A route can leave equipment behind.
The milestone dependencies describe the demonstration. They do not establish
that every successful plan must pass through those states.

```sh
python tools/study.py target/time-study tests/study-temporal.json semantic temporal --protect-work --ir-coverage
```

Use the same pair on the development and transfer suites. The temporal suite
is a development reproducer, so keep its results separate from transfer.
See [temporal search](ir.md#temporal-search) for event diagnostics.

# Fresh puzzle search

The [five fixtures](../tests/puzzles) supply unordered state predicates, relevant object IDs, the story digest, an actor-mode switch and a terminal instruction. Each story has twelve milestones selected by hand from early, intermediate and late states along a known win. They are useful signs of progress and may include optional actions. Neither their count nor their difficulty measures the fraction of a game solved.

## Run a search

Build the release solver and install the pinned stories. The [native search](../src/puzzles.rs) starts at the initial prompt. It accepts no prefixes, operation blocks, demonstrated transitions or order edges. It does not open a walkthrough. Keep generated paths and ledgers private.

```sh
umask 077
target/release/invisisolver target/planetfall.z3 --puzzles \
  tests/puzzles/planetfall.json milestones 20000 512 1 >target/puzzle.json
jq '{achieved,reached,unseen_atoms,terminal,probes,errors,commands}' target/puzzle.json
```

Each goal is a conjunction of exact `parent [object, destination]`, `attribute [object, bit, boolean]` and `global [slot, value]` tests. A destination of zero means detached. Every atom in a goal must hold at the same input prompt. Once achieved, a milestone stays credited along that path even when the object is later consumed. The task supports up to 64 milestones. A terminal PC hit is provisional until the independent interpreter confirms the ending and score or rank.

All modes generate commands from live object scope, grammar and direction properties, using the robot generator for Suspended. They also offer waiting and leaving a containing object. A wait chain can continue through prompts without novel object facts. A non-novel wait only expands to another wait. Each VM attempt costs one probe, including failed speculative commands. Set `INVISISOLVER_TRACE=1` for paths, options and VM errors.

* `flat` expands breadth first using a shared width-one novelty table. Goals are scored after each probe.
* `milestones` prioritizes the number of distinct milestones already reached, then the number of currently matching atoms in unfinished goals, then shorter paths. Novelty is partitioned by the achieved set. Wait transitions get a separate partition per room, so observing an event elsewhere cannot suppress the same event at an exit.
* `subsets` uses the same ranking as `milestones`. It also admits the first occurrence of each nonempty set of currently true atoms within an unfinished conjunction, per achieved milestone set. It records only observed combinations. It does not combine observations from separate paths. States with the same subset can still differ in location, timing or other prerequisites.
* `inferred` requires a [compiled task](#infer-acquisition-dependencies). It extends subset search with unscored prerequisites, story-derived grammar bindings and weight estimates.
* `access` uses [live room routing](#live-room-routing) to prioritize commands for unfinished object goals and their dependencies.

`achieved` belongs to one returned path. `reached` is the union across branches with individual witnesses. `unseen_atoms` lists zero-based positions in each conjunction never observed at successor prompts. An empty list on an unreached goal signals a failure to establish the atoms together. Pruning and a finite budget can miss feasible plans.

## Evaluate

Use the [Stoneburner environment](stoneburner.md). The optional calibration command requires the [guided](guided.md) and [Planetfall](planetfall.md) fixtures. It checks the supplied goals against independent winning replays. It sends no data to the autonomous run. The comparison can run without any walkthrough files.

```sh
python -m tools.puzzle_study target/reference-check --calibrate >target/calibration.json
python -m tools.puzzle_study target/puzzle-study >target/puzzle-study.json
python -m tools.puzzle_study target/subset-study --subsets --match-work >target/subset-study.json
jq '.arms, .milestones["planetfall-1"] | del(.witnesses)' target/puzzle-study.json
```

The [scorer](../tools/puzzle_study.py) reconstructs fields from a fresh IR replay of every credited witness. It verifies that all members of a conjunction hold together and that every branch in the reported union is accounted for. Only full endings require dfrotz confirmation. The study freezes the binary, interpreter, story bytes, task definitions, scoring code, seeds and search bounds. It protects wins, single-path milestones, union coverage and probes. Winning path lengths are compared only on paired wins.

## Infer acquisition dependencies

[The compiler](../tools/puzzle_ir.py) takes a V3 story and the existing
unordered task. It uses the lifted dispatch graph and object callbacks.
It does not read a solution, ZIL source, trace or recording.

```sh
umask 077
mkdir -p target/inferred-tasks
for story in planetfall suspended zork1 zork2 zork3; do
    python -m tools.puzzle_ir "target/$story.z3" "tests/puzzles/$story.json" \
        >"target/inferred-tasks/$story.json" || exit 1
done
target/release/invisisolver target/planetfall.z3 --puzzles \
    target/inferred-tasks/planetfall.json inferred 40000 512 1
python -m tools.puzzle_study target/inferred-study --tasks target/inferred-tasks \
    --inferred --match-work --probes 40000 >target/inferred-study.json
```

For a possession goal, the compiler finds doors dominating the object's
starting room on the [static map](room-map.md). It follows a flag required to open the door to
an object whose acquisition sets that flag. Positive parser tests on
that object's attribute writers suggest a key. A callback transferring
the key to the actor supplies the tool, action numbers and indirect
objects. At runtime the grammar supplies verbs and prepositions for
these actions when both objects are in scope. The planner credits
support possessions in its search history only. Scoring and independent
replay still use the original goals. The combined history has 64 bits.

The compiler recognizes an acquisition helper comparing a sum of two
recursive weight calls with a global limit. It extracts the weight property
and the attribute that excludes children from the sum. When the target
lies in the current room, the planner retains improvements in excess
weight and prefers smaller deficits at equal history counts. It chooses
drops through ordinary action generation. The VM decides whether a
pickup succeeds.

These patterns produce candidate dependencies. A door can have a bypass,
a handler can have unrelated branches, and other games can implement
capacity differently. Unsupported chains leave the policy equivalent
to `subsets` when no hints are emitted.

## Live room routing

Regenerate the compiled tasks above to include the direction graph.
Both arms use the same compiled files and original scoring goals.

```sh
target/release/invisisolver target/planetfall.z3 --puzzles \
    target/inferred-tasks/planetfall.json access 40000 512 1
python -m tools.puzzle_study target/access-study --tasks target/inferred-tasks \
    --access --match-work --probes 40000 >target/access-study.json
```

[Compilation](../tools/access.py) folds tests on the source room and
direction, retaining global and attribute tests for evaluation at the
current prompt. The [planner](../src/puzzles/access.rs) follows containment
to locate each actor and target. For each actor it runs Dijkstra's algorithm
with a pair of costs, minimizing the number of failed or unknown crossings
and then the number of moves. Rooms with zero failed or unknown crossings
form the estimated reachable region. The planner keeps every equally
cheap predecessor and backtracks through the resulting directed acyclic
graph. It can recommend all tied first moves without enumerating all paths.
Conditions may change en route.

For each destination beyond the region, the planner follows the first
blocking door's inferred dependencies recursively, skipping held resources
and breaking cycles. It prefers first moves, available commands mentioning
local targets or their containers, and drops for an overweight pickup.
At equal progress, other commands are deferred for later expansion from
the same VM state. A finite budget can run out before those commands run.
Every preferred action still costs a VM probe.

Routing uses directional properties and exit routines. Special transfers,
arrival redirects and goals expressed only as global variables still rely
on exploration. Guard evaluation can identify a blocked crossing without
knowing how to enable it. Resource inference currently recognizes the
door and tool pattern described above.

## Development panel

Each run starts from boot at seeds 1, 2, 3 and 42 with a maximum path length of 512 inputs. The fixed-budget comparison permits 20,000 probes per search. A second comparison gives each milestone run exactly the probe allowance its flat counterpart actually spent. The cap is determined by work alone. No commands or discovered states pass between arms.

```sh
python -m tools.puzzle_study target/puzzle-matched --match-work >target/puzzle-matched.json
jq '.milestones["zork2-1"] | {first,missing,unseen_atoms}' target/puzzle-study.json
```

The guided calibration met all 240 milestone checks. The following examples use the first reference milestone missing from all branches of each seed 1 fixed-budget search. This is an offline comparison. The reference order need not be necessary.

| Story | First missing reference milestone | What to investigate |
| --- | --- | --- |
| Planetfall | Ladder held by the player | Navigation, lock state and carrying capacity after reaching the flask |
| Suspended | Ramp left at Hallway Junction | Placement and coordinated travel after Sensa acquires the tools |
| Zork I | Troll removed | Weapon access and combat outcomes after opening the trapdoor |
| Zork II | Gazebo supplies held together | The novelty filter rejected all pairs. See the successor audit below. |
| Zork III | Amulet held by the player | Repeated attempts and underwater timing |

A missing predicate establishes a bounded miss. It cannot distinguish an absent command from a pruned predecessor without further intervention.

### Results

The counts below sum milestones on the best single path for each of four seeds. Each story contributes 48 possible checks.

| Game | Flat | Milestones at matched work | Milestones at fixed budget |
| --- | ---: | ---: | ---: |
| Planetfall | 0 | 20 | 24 |
| Suspended | 4 | 8 | 8 |
| Zork I | 12 | 24 | 24 |
| Zork II | 8 | 15 | 15 |
| Zork III | 8 | 13 | 13 |
| Total | 32 | 80 | 84 |

Neither policy reached a winning ending. The milestone policy improved single-path counts in every case. At 255,966 probes per arm, coverage across branches rose from 49 to 80. Stoneburner blocked the candidate because Zork III seed 1 lost the key on a separate branch. The best single path there gained the torch alongside the lamp and bread. The fixed-budget run spent 400,000 probes and also incurred work losses on 16 cases where flat search exhausted its queue early.

Zork III speculative actions produced VM errors, including attempts to store outside dynamic memory. The flat search counted 339 failed probes, the matched milestone run 716 and the fixed milestone run 731. These probes consumed budget and contributed no successor. No other story reported probe errors. The comparison remains experimental.

### Auditing a rejected successor

Set `INVISISOLVER_TRACE=1` to see the expanded path and each ordinary
successor's live facts, novelty decision and queue admission on stderr.
Fact indices are zero-based within each fixture goal. Wait-only continuations
are omitted. Keep traces private.

```sh
INVISISOLVER_TRACE=1 target/release/invisisolver target/zork2.z3 \
  --puzzles tests/puzzles/zork2.json milestones 20000 512 1 \
  >target/gazebo.json 2>target/gazebo.trace
grep 'facts=.*gazebo.*gazebo' target/gazebo.trace
```

With the e8425b0 policy, the first gazebo expansion retained each single
possession. The next three expansions rejected every ordered pair.
Across the run all 20 successors holding two of the three items had
`novel=false keep=false`. In a diagnostic build, allowing only the first
such rejection (probe 355) through the admission check left the priority
rule unchanged. The planner expanded it and completed the conjunction at
probe 404. Independent dfrotz replay confirmed the three possessions.
Probe numbers depend on command order and are only identifiers for this
experiment. The override is absent from the solver.

To reproduce the effect without editing the solver, copy the fixture under
`target/` and add a separate goal containing any two gazebo facts, retaining
the original three-fact goal. All three choices reached the original goal
under the same bounds. This second control changes both novelty partitioning
and priority. Only the single-admission experiment isolates pruning.

### Goal subset experiment

The hypothesis was that retaining observed partial conjunctions would
recover the gazebo without changing priorities or supplying extra goals.
The `--subsets --match-work` study compared `milestones` and `subsets`
in one release build on seeds 1, 2, 3 and 42, with depth 512 and 20,000
probes per case. Both arms spent 400,000 probes. Single-path checks and
union counts each rose from 84 to 87 out of 240. Neither arm won a game.
Both recorded 731 failed VM probes in Zork III.

Zork II gained the gazebo on all four seeds. On seed 1 the policy retained
the pair at probe 355 and completed the goal at 404. On seed 2 it lost
the club within budget, leaving the count unchanged. The other games
showed no milestone gains. Stoneburner nominated the candidate on counts,
which do not protect individual goal identities. The policy remains
experimental pending independent confirmation. Both protected literal
suites retained their results against fcc2af3.

### Planetfall ladder audit

With the 66a24d1 `subsets` policy, seed 1, depth 512 and 20,000 probes,
the route through the flask retained the magnet at probe 9821. The
northeast exit at 10332 then failed novelty. Admitting only that successor
moved the rejection to the next forward move at 11312. No expansion in
the crevice room carried the magnet in the original run.

A diagnostic task added possession of the magnet as a milestone. That
brought it to the crevice. The generator in [grammar.rs](../src/grammar.rs)
offers containment with “in” but omits placement with “on” and “over”.
From this state dfrotz rejected putting the magnet in the crevice and
taking the key directly. Putting the magnet on or over the crevice
transferred the key to the player.

A private diagnostic build appended one placement action to the ordinary
options in room 50. With the magnet milestone, the key appeared at probe
14169 but the southward return was pruned at 15466. Crediting key possession
enabled travel to the lock and the existing generator supplied the unlock
action at 18147. Opening the door also requires removing the padlock.

The following controls used 80,000 probes each, the same seed and depth,
and no admission overrides. Extra predicates are cumulative. The first
three require objects 94, 12 and 141 respectively to have parent 52.
The last requires objects 94, 141, 53, 123 and 214 together in room 187.

| Extra predicates | Placement offered | Ladder held |
| --- | --- | --- |
| None | Yes | No |
| Magnet | Yes | No |
| Magnet, key | Yes | No |
| Magnet, key, padlock | Yes | No |
| All four including unloading | No | No |
| All four including unloading | Yes | Yes |

On reaching Storage West, the first ladder attempt failed at 24931.
Independent replay reported excess weight. Testing all drop sets of up
to five of the seven loose items found no success below five drops and
five successful sets of size five. The diagnostic goal used one such set.
The planner reached the ladder at 25432. A fresh dfrotz replay of its
61 commands confirmed that attempting to take the can dislodged the
padlock, then four explicit drops freed enough capacity.

This is a seed-specific assisted witness. The controls establish a missing
action and concrete pruning decisions. Added goals change both ranking and
novelty, so these runs cannot establish that every hint is necessary.
The shipped generator and fixtures are unchanged.

### Story-derived ladder experiment

The experiment tests whether static IR analysis can replace the manually
supplied magnet, key, padlock, placement and unloading hints above. It
keeps the original ladder possession goal. The compiler recovered two
binary action IDs with two possible indirect objects. It also identified
the recursive weight property, the exclusion attribute for carried items
and the global limit. No drop list or command sequence enters the task.

In a seed 1 ablation with 40,000 probes and depth 512, the planner reached
the following points from boot.

| Inference enabled | Observed result |
| --- | --- |
| All features | Ladder acquired at probe 23,624 |
| Without support possessions | No expansion at the crevice carrying the magnet |
| Without grammar bindings | Reached the crevice with the magnet but missed the key |
| Without weight inference | Attempted ladder pickup at probe 26,652 without acquiring it |

Independent dfrotz replay confirmed the 61-command acquisition path.
The solver used a waving action and chose five drops, keeping the key
and padlock. Removing the ladder goal from the task eliminated the
inferred dependencies.

At 40,000 probes per case across the five stories and four seeds,
Stoneburner nominated the experimental policy with no measured losses.
Both arms spent 800,000 probes. Single-path checks rose from 95 to 97
and union coverage from 97 to 99. Neither arm won a game. Both recorded
1,101 failed VM probes. Both protected literal suites retained their
results against 7b1f3e6. The compiler emitted no hints for the other
four stories, so this study establishes no transfer to another game.

Planetfall seeds 1 and 3 acquired the ladder. Seeds 2 and 42 admitted
the door-opening successor but never attempted pickup within the panel
budget. Separate follow-up runs at 80,000 probes each acquired it on
both remaining seeds. Fresh dfrotz replays confirmed possession on
all four routes. The follow-ups are outside the paired comparison.

### Live routing experiment

The hypothesis was that ranking commands by live route cost would reduce
the probes spent reaching known goals. The reference was `inferred` in
the same release build. Both arms used the same five compiled tasks,
seeds 1, 2, 3 and 42, a depth bound of 512 and 40,000 probes per case.

A development variant that kept only one cheapest predecessor lost the
club on a separate branch in Zork II seed 3. After the gazebo, north then
southwest and south then west both reach Path Near Stream. With identical
subsequent inputs, independent replay found the club only after the first
approach. The single-predecessor run rejected the second step of that
approach at probe 27,479. Keeping tied predecessors recovered the club
at probe 33,916. The distinction concerns route selection. The map still
cannot predict all outcomes of the Carousel Room.

| Planetfall seed | First ladder probe with live routing | Commands in verified path |
| --- | ---: | ---: |
| 1 | 7,852 | 61 |
| 2 | 10,757 | 62 |
| 3 | 10,617 | 63 |
| 42 | 10,083 | 62 |

Independent dfrotz replays confirmed all four pickups. On seed 1 the
reference needed 23,624 probes to discover the same 61 commands. The
search records count includes discarded snapshots' path metadata. One
local 40,000-probe run measured peak RSS of 12,984 KiB for the reference
and 11,764 KiB for live routing. This single measurement cannot establish
a general memory improvement.

With tied predecessors, both policies spent 800,000 probes. Single-path
checks rose from 97 to 99 and coverage across branches rose from 99 to
101. Planetfall seeds 2 and 42 gained the ladder. The other four games
retained the same goal coverage. Failed speculative VM probes fell from
1,101 to 1,028. Neither arm won a game. Both protected literal suites
retained their results against b24df85. Stoneburner nominated the
candidate with no measured losses. These are development cases, including
the seed used to investigate the club. The policy remains experimental.

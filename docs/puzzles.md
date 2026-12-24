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

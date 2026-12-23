# Planning from learned action rules

For the three-game comparison, see the [assisted IR panel](ir-panel.md). This guide covers the Suspended learner and its native scheduler.

The learner needs a successful trace. The planner takes a story, a goal, an unordered rule model and a seed. Its CLI accepts no walkthrough or initial snapshot. The model contains learned commands, including reset codes, object changes and prerequisite relations. It retains substantial information from the solution.

## Reproduce

After [fixture setup](navigation.md), install jq and dfrotz 2.54. Graphviz is optional for rendering the dependency graph.

```sh
cargo build --release --locked
RAYON_NUM_THREADS=2 tests/regress.sh
cd target/oracle
jq -rs -f ../../tests/regress.jq model.json result.json | dot -Tsvg >graph.svg
```

The script uses the seed-one [selection experiment](selection.md) to obtain training data. It reverses the serialized rules, invokes the solver in a separate process from an empty working directory and verifies the result in dfrotz. It also checks two inventory goals and a joint location goal against dfrotz. To run the two phases separately, use these commands from the repository root.

```sh
solver=target/release/invisisolver
goal='your ranking was 1'
"$solver" target/suspended.z3 --learn-actions "$goal" target/oracle/train 1 >target/model.json
"$solver" target/suspended.z3 --regress "$goal" target/model.json 1 >target/solution.json
jq -r '.commands[]' target/solution.json | /usr/games/dfrotz -m -p -s 1 target/suspended.z3
"$solver" target/suspended.z3 --regress 'in=camera:Poet' target/model.json 1
```

## What gets learned

- Compare the demonstrated transition with a look control on the same prompt. Record masked attribute and parent changes, robot positions and the location of an item carrier before a handoff. Separate pickup contexts can produce distinct rules for the same input.
- Infer travel destinations and duration estimates from consecutive robot parent changes. A fork distinguishes ongoing travel from a subsequent order moving the same robot. Durations count observed prompts and only guide the search.
- Substitute a look for each order in parallel and replay later commands. If a later guard, effect or terminal observation fails, add a candidate dependency. Protect consumers before another command overwrites the same field. Require tasks at a location before departure. Remove transitively redundant edges.
- Probe additional legal actions at the initial prompt and retain observed object changes. Assign stable IDs after sorting by command and transition. The export omits turn numbers, scheduled waits, prompt memory, RNG snapshots and the demonstrated ordering.

## What the planner computes

The release, seed and trained goal identify the model. A different containment goal can select rules that produce requested parent assignments or arrivals. For the trained goal, start from its terminal rule. Traverse prerequisites backwards in reverse topological order and propagate longest remaining durations. This takes linear time in the number of rules and edges. The resulting priorities order candidate actions.

Start a new interpreter at the pinned seed. Test locations and object guards before issuing actions. Fork the current prompt and verify the predicted effects against the actual VM. Track travel until arrival, rejecting stalled or looping trips and missed tasks at intermediate stops. The planner can add waits and looks during travel. Limited discrepancy search first tries the highest-priority feasible choice at every prompt, then permits more deviations. Success requires a real VM goal hit.

## Suspended release 8

| Goal | Relevant rules out of 69 | Inputs |
|---|---:|---:|
| Rank one | 52 | 57 |
| Camera held by Poet | 17 | 23 |
| Fuse held by Iris | 19 | 23 |
| Poet at Weather Monitors and Iris at Main Supply Room | 3 | 2 |

The rank-one plan used 2,558 trial inputs during search. Its execution differed from the training schedule at 39 input positions. Five waits were generated. dfrotz verified rank one with 8,000 current casualties. The joint location goal used an opening move absent from training.

The victory graph retained all 52 demonstrated non-wait operators and excluded 17 additional initial probes. Its 72 edges are hypotheses from one context. Delays, parser effects and RNG consumption can produce spurious dependencies. Rules are single-use per instance, and the travel model assumes a simple uninterrupted path. Search can be exponential. This prototype cannot solve an unfamiliar binary without learned operators, establish minimality, or prove an unsolved goal impossible.

## Hand-pruned IR experiment

For Suspended release 8, install the Python dependencies from `requirements.txt`
and use the same story, release binary, jq and dfrotz as above.

```sh
RAYON_NUM_THREADS=2 tests/suspended-ir.sh
```

The script learns from the seed-one [selection](selection.md) fixture. It
removes the terminal rule and every circle command, renumbers the remaining
operators and writes the result to private storage. Run the planner separately
with only the stripped operators and story available.

```sh
python -m tools.suspended target/oracle/physical.json --seed 42 >target/plan.json
jq -r '.commands[]' target/plan.json | /usr/games/dfrotz -m -p -s 42 target/suspended.z3
```

The hand-selected slice follows the ZIL routine `CIRCLE-FCN` in `objects.zil`.
The tool lifts the matching Z-code at byte 54412. Z3 searches for a path to
either code flag write and checks counterexamples to each proposed repair
guard. The fuse must be in the machine and both wire globals must identify
the working replacements. The tool translates those globals into parent
goals using the reverse half of each learned cable exchange. It explicitly
adds the camera acquisition that causes the game to select the code.

The existing regression planner schedules these goals in a fresh interpreter.
The experiment rebinds the physical rules to the requested seed and checks
their effects during execution. It retains the training seed in the report.
The rule set still supplies the repair vocabulary, travel, timing and
dependencies. Training order matters because the fuse starts installed and
can be removed while pursuing another goal.

The tool reconstructs the relevant globals, parent and circle attributes
from prompt deltas and assumes the circle table is constant. It binds two
symbolic direct objects to the table domain, unrolls the eight-entry scan,
and passes the first successful selection's memory to the second. The target
is the call to `END-GAME` at byte 54670. This assumes no intervening change
to the selected fields and uses a fixed Iris command template. The independent
dfrotz replay checks completion and rank, including effects outside the slice.

The local replay check produced 55 scheduled commands and two synthesized
presses on seeds 1, 2, 3 and 42. Each run finished at rank one in 64 cycles
with a distinct pair. This tests transfer of the reset decision within one
release. It leaves discovery of the repair actions and the slice itself open.

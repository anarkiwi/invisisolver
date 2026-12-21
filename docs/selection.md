# Backward action selection in Suspended

After [fixture setup](navigation.md), run the selection experiment. By default, training, ordering and replay use seed 1. The fixed policy retains the selected reset commands. The test requires replay to issue exactly one VM input per command. To opt into the transfer experiment, supply a last seed greater than 1. Use jq and dfrotz 2.54.

```sh
cargo build --release --locked
RAYON_NUM_THREADS=2 tests/selection.sh
cd target/oracle
jq '.steps[] | select(.turn==29 or .turn==39)' selected.json
jq -r '.commands[]' live1.json | /usr/games/dfrotz -m -p -s 1 ../suspended.z3
```

## Inputs and exclusions

The selector uses seed one's [rank-one demonstration](navigation.md). It records VM snapshots at every input and keeps the travel and wait slots. The experiment converts other inputs to an unordered, deduplicated vocabulary. It removes single-object pickups, drops the robot identity for most other orders and replaces both reset commands with a template. It retains compound pickups, the multi-robot order and story-specific puzzle vocabulary. No other solution enters selection or execution.

The CLI accepts one candidate per line in the pool file. A leading `*,` expands over the story's addressable robots. A literal `{object}` expands over short object names found in the story dictionary. The executor can substitute names from the same initial parent group as the selected object. This is a heuristic for finding related objects. The selector also generates commands from the visible and held objects at each prompt, using the same machinery as `--actors`.

## Backward pass

Starting at the final prompt, keep a continuation that reaches the target on its last command. At each earlier movable slot, try omitting the command. Otherwise execute the pool and local candidates in parallel from that snapshot. Try neutral controls first, then favor candidates matching object bytes that differ from a look control and may be read by the continuation. Break ties by length and text. Accept an input only after its resulting prompt passes the complete suffix replay. Verify the assembled plan from the initial prompt.

The trace tracks reads before writes. When walking backwards, remove written addresses and add the reads. The resulting byte set is a ranking aid computed from separate demonstration prompts. Earlier substitutions can change the actual read set. The algorithm greedily commits to a suffix, so failure to extend it does not establish impossibility.

`selected.json` records per-turn candidates, selected commands, preferred address/value pairs and parent or attribute differences against the demonstrated transition on the same prompt. This comparison excludes the stack, globals, RNG, properties, object list ordering and terminal transitions.

The `--execute` command defaults to the seed stored in the plan, falling back to 1 for older plans without one. An explicit CLI seed overrides the stored value. Match dfrotz with `-s` and the same seed.

## Transfer to new seeds

Run `tests/selection.sh 101` from the project root for the multi-seed experiment. The experiment feeds the selected commands to [the order planner](ordering.md), remaps the alternative bindings to their new positions, and erases the two selected reset inputs. The resulting `policy.json` contains the story identifier, fixed inputs and possible bindings. No demonstration snapshots or successful reset pair are needed at execution time.

```sh
../release/invisisolver ../suspended.z3 --execute 'your ranking was 1' policy.json 42 >play42.json
jq -r '.commands[]' play42.json | /usr/games/dfrotz -m -p -s 42 ../suspended.z3
```

The executor restores the VM at each choice point to try alternative bindings. It returns a legal command sequence only when the last input reaches the target. This assumes deterministic replay for a fixed seed and the ability to fork. It does not infer codes from text or recover from timing changes that require alternate travel or repairs.

## Release 8 results

The 23 pool entries expanded to 172 unique inputs. Including generated orders and controls, the selector evaluated 13,860 one-step candidates. It changed 11 of the demonstration's 57 inputs. Nine were pickups. Sensa dropped the wedge at turn 29 and Iris pressed the button at turn 39. Each replacement preserved the compared parent and attribute fields on its original prompt.

The ordering stage moved 14 actions. The two reset positions each had eight candidate bindings. For seeds 1 through 101, the executor used 58 to 118 VM inputs per run including speculative branches and produced 28 distinct reset pairs. All 101 exported scripts achieved rank one with 8,000 current casualties in dfrotz. Only seed 1 supplied training data.

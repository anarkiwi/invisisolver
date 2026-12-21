# Reordering Suspended actions

Run the [navigation setup](navigation.md) and install Graphviz for SVG output. The integration test obtains the compressed plans if missing. It checks preservation of the command multiset, travel and waits, then plays the new orders in dfrotz for each seed.

```sh
RAYON_NUM_THREADS=2 tests/ordering.sh
cd target/oracle
dot -Tsvg order1.dot >order1.svg
jq '.actions[] | select(.assigned != .turn)' order1.json
jq -r '.commands[]' order1.json | /usr/games/dfrotz -m -p -s 1 ../suspended.z3
```

For another trace, run `invisisolver STORY --order GOAL COMMAND_FILE [SEED]`. Use a winning script with lowercase, explicitly addressed orders and one command per line. The first goal hit must occur on the last command. The prototype recognizes Suspended robot names, `go` commands and the short direction forms produced by the navigation solver. Waits and travel keep their input positions. Vehicle operations are among the actions to schedule.

## Learning

1. Record each addressed robot's parent object at the action prompt. Allow the action at free turns where these parents match in the demonstration.
2. Fork the prompt and execute `look`. Keep changes to parent IDs and attribute bits that differ from this control. A field number from 0 through 3 identifies the attribute byte in a V3 object record. Field 4 is the parent. Compare the masked values in `before` and `after`. The goal transition provides no following prompt.
3. In parallel, replace each candidate action with `look` and replay the remaining original inputs. Record an ordering edge to a later action with measured effects if its actor position, starting values or resulting values no longer match. Stop recording at termination. Remove transitively redundant edges. The reduced predecessors appear in `requires` by original one-based turn number.

These are order hypotheses within this trace. A substitution may affect parser context, a timer or RNG. A missing downstream effect can reflect multiple intermediate failures. Absence of an edge does not establish independence. Global-only effects are invisible to this object model.

## Planning

Clear the movable inputs and reindex their instances by command text. For each subset already assigned, the number of assigned instances identifies the next free turn. Count completions by summing over unused actions whose allowed turns and predecessors match. Cache the count and only choices with a feasible continuation. The count treats repeated command instances as distinct. The table can grow exponentially and counts use checked 128-bit arithmetic.

From the initial prompt, try candidates in earliest-deadline order, breaking ties by command. Check the live actor locations and masked starting values, execute in the VM and check resulting values on nonterminal transitions. Backtrack from failures. Only the static counting stage merges subsets. The live search keeps different VM histories separate. A goal hit is accepted only on the last input. The solver returns the first verified schedule, which may be the supplied one.

## Release 8 experiment

The rank-one demonstration for each of seeds 1, 2 and 3 had 17 travel orders, five waits and 35 movable actions. Of the latter, 32 showed a measured object change. The exceptions were the weather dial, climbing onto the ramp and the terminal reset input.

The 285 observed ordering edges reduced to 47. The static model visited 1,038 nonterminal subsets and allowed 5,166,000 orders. This is a count under learned constraints, not a count of wins. Live search tried 1,126 VM inputs per seed, excluding learning. The generated plan moved 14 commands for seed 1 and 16 for seeds 2 and 3, which also reversed the reset codes. All three replays ended at rank one with 8,000 current casualties.

For example, both IC insertions precede the button press. The order between those insertions remains open in the graph. Poet takes the camera at turn 50 instead of 28 while Iris installs the fuse at 41 instead of 50. This demonstrates flexibility given the same travel schedule, action multiset and known reset codes. It does not establish a minimum puzzle size or a policy for unseen seeds.

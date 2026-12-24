# Planetfall with a walkthrough

The Rust solver uses release 37 and Paul D. Smith’s [Planetfall walkthrough](https://www.ifarchive.org/if-archive/infocom/hints/solutions/planetfall.step1). It parses the eight instruction sections, starts a fresh seeded interpreter and issues ordinary player commands. It reads live memory without editing it. The route, puzzle order, object names, shuttle schedule and many individual commands come from the guide. The [Planetfall plan](../src/guided/planetfall.json) supplies the decisions below through the [shared planning IR](plan-ir.md). The generic search policies are unchanged.

## Run

Follow the [build instructions](../README.md#build-and-run). Fixture setup downloads and verifies both files. Use a positive seed, defaulting to 1. The solver writes progress to stderr and a JSON witness to stdout.

```sh
umask 077
target/release/invisisolver target/planetfall.z3 --planetfall target/oracle/planetfall.step1 3 >target/planetfall.json
jq '{seed,score,colors,repairs,milestones,turns:(.commands|length)}' target/planetfall.json
```

To solve and replay independently, install jq and dfrotz 2.54 at `/usr/games/dfrotz`. Run the following from the repository root.

```sh
tests/planetfall-solve.sh 1 2 3 41 42
```

The script writes a JSON witness, command file and transcript for each seed under `target/planetfall-solve`. Keep those files private. It requires all three repairs, the promotion to Lieutenant First Class and the explicit 80/80 score in the independent replay. The repair array is ordered by communications, course control and defense.

## Decisions during play

| Phase | Condition and response |
|---|---|
| Escape | Wait for the pod door to open. Check that the player is in the webbing and wait for the landing stage before using the guide’s disembarkation sequence. |
| Communications | Read the requested chemical color before each trip. Confirm the dose counter decreases. Deliver at most two doses before sleep and splice a third trip into the return from the kitchen if required. |
| Course control | Check that the replacement succeeded and that the player reached the repair room. |
| Defense | Check Floyd’s presence before each order. Verify the player holds the board before leaving and check the defense flag after installation. |
| Computer | Wait for Floyd to notice the light. Use the guide’s laboratory and teleportation route, then fire until the speck disappears. Switch settings and fire until the laser reaches the required heat. |
| Ending | Check the three repairs and lift location. Wait for the door to open and verify both promotion and score. |

The story and guide digests are pinned. A failed checkpoint returns an error. Event loops are bounded at 1,000 iterations each. The [assisted IR panel](ir-panel.md) remains a separate experiment with its own fixed seed-1 fixture.

## Development verification

Running `tests/planetfall-solve.sh {1..100}` under Bash verified promotion and 80/80 on all 100 seeds. The plans used 332–379 commands. Fifty-one runs made two coolant deliveries and 49 made three. Seed 1 reproduced the 334-command reference exactly. Seeds 41, 69 and 77 exposed the need to check Floyd’s location again between orders. This is a development set, including the cases used to correct the solver.

## Story-only experiment

Use `python -m tools.specialized_win target/planetfall.z3` to recover the
promotion output address from the story and run the [shared planner](story-win.md).
The lower-level experiment below accepts an explicit address.

Build the release interpreter, install the Python dependencies and dfrotz,
and put a private copy of release 37 in a directory as `planetfall.z3`.
The positional argument is the instruction address of the victory output
in this release. The working directory for the example is the project
root. Keep the JSON evidence private.

```sh
umask 077
mkdir -p target/story-only
cp target/planetfall.z3 target/story-only/
python -m tools.blind_game 78302 --target target/story-only --seed 1 >target/result.json
```

The planner starts at boot. Its only game inputs are the story and the
output address. It reads no external route, command history, trained
graph or walkthrough. It reconstructs the ending guards, movement and
inventory rules, callback registrations, carrying limits and control
operands. The [joint planner](story-plan.md) selects producers, including
repeated uses, and derives ordering constraints from reads and writes.
For example, recruitment makes an actor available and a transfer can
remove that availability. `dependencies` records the fields that justify
each ordering edge. `objectives` records the command count after each operation.
`rejected` records failed movement proposals. The VM checks the terminal
room and repair flags. A separate dfrotz replay checks the score and
promotion.

The code contains hand-written Planetfall planning rules informed by
earlier guided experiments. They specify which kinds of operations to
look for, how to group them, and when to stage equipment, rest and use
consumables. For example, the solver traces an authorization requirement
through doors and tool transfers. It chooses a deposit site by directed
travel distance when the
carrying limit prevents one or more pickups. This assumes the reserve
can stay there until the conflicting pickups finish. It protects an
actor's earlier work when another operation removes that actor. The
planner derives object identities, control values, room paths, callback
phases and the delivery count at runtime.

This experiment targets one release. It assumes unique bindings for
several puzzle roles, uses a single topological schedule and can stop at
an unmet precondition. It does not establish general story discovery or
performance across arbitrary seeds. The tests run in an isolated directory
with the story alone. The incumbent Rust search policy is unchanged.

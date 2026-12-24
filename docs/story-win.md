# Plan toward a supplied story ending

Build the [release interpreter](../README.md#build-and-run), install the
[Python dependencies](stoneburner.md) and install dfrotz 2.54 at
`/usr/games/dfrotz`. Supply a private copy of one of the releases below.
The filename is arbitrary. Run from the repository root.

## Generic search

Supply a unique literal fragment from the desired output with `--ending`.
Use repeated `--require` arguments for additional replay checks such as a
score. The planner receives no release name, walkthrough or solution graph.

```sh
umask 077
python -m tools.story_win target/zork1.z3 --ending 'Inside the Barrow' \
  --require 'Your score is 350 (total of 350 points)' >target/search.json
```

The solver lifts the story, identifies the output handler, compiles room
transitions and checks which predicates have reachable producers. It can
expand a score gate into visits and deposits, bind inventory-gated travel,
and observe timed openings. It regresses the requested room and state
tests together. The default search bounds are 10,000 settled states per
query and 16 wait turns per event probe (`--limit`, `--wait-limit`).

Only `solved: true` certifies that dfrotz printed the supplied markers.
A marker for a room description tests arrival only. For example,
`--ending 'You are behind the white house.'` gives a short reachable
goal in Zork I. When the ending is blocked, `prefix` is a partial
native replay for the predicates in `achieved`. The solver tries adding
one requirement at a time, preserving all requirements it already met.
`unreachable` refers to the compiled model. A missing transition in
that model can leave a solvable puzzle out of reach.

The search propagates finite values along room transitions, restricts
actions to their receivers and derives pickup sites from creation effects.
It uses simultaneous action guards and shortest travel through required
producers to bound the cost of reaching a partial plan. Timed transitions
are checked against the interpreter at the prompt where they complete.

For a repeated delivery, the planner removes each possible acquisition and
checks whether the destination remains reachable. This identifies access
requirements that can be secured before carrying the payload. The planner
chooses each production action from the live request. It can stage a
portable counter reset on a repeated room visit and verify its effect.
`checkpoints` records production and delivery boundaries. `transfer_prefix`
holds the corresponding replay. A complete cycle is followed by another
search from the observed state.

### Experimental results

The four seed-1 runs with default bounds and the ending and score checks
in `tools.plan_study.ENDINGS` have **no verified full-game wins**.

| Story | Verified progress | Remaining gap |
| --- | --- | --- |
| Planetfall | Both requests delivered and one repair flag set in 128 commands | Two repairs and the final journey |
| Zork I | One deposit and one scoring visit in 12 commands | Two of 19 deposits lack relaxed support and 16 more lack a joint replay |
| Zork III | Two equipment requirements together in 15 commands | Five missing equipment transfers |
| Suspended | Three caller requirements recovered from code | Multi-actor movement and scheduling have no replay |

Room and item reachability in the relaxed model can combine mutually
exclusive alternatives. Only a replay establishes that they coexist.

## Release-specific reference strategies

The following commands run the separate reference implementations.

```sh
umask 077
python -m tools.specialized_win target/planetfall.z3 >target/promotion.json
python -m tools.specialized_win target/zork1.z3 >target/barrow.json
python -m tools.specialized_win target/zork3.z3 >target/quest.json
python -m tools.specialized_win target/suspended.z3 >target/reset.json
```

Use `--seed 2` to change the default seed of 1. Use `--solver` and `--vm`
for alternate interpreter locations. Each run identifies the release by
SHA-256 and copies the story into a temporary directory for private VM
probes. The planner receives the story, interpreter path and seed. It
loads no walkthrough, saved position, prior command history or learned
model. The solver code contains release-specific puzzle strategies,
object identifiers and command vocabulary informed by earlier guided
experiments.

The JSON includes the story digest, seed, commands and ending markers.
Inspect `goal` for the recovered output address, owning routine and
prerequisites. Zork III also reports the equipment check under `gate`.
A fresh dfrotz process must reach both the ending and the maximum result
before the CLI reports success. A failed plan or replay raises an error.
Keep command histories and diagnostic logs private.

| Release | Ending | Result on seeds 1 and 2 |
|---|---|---|
| Planetfall 37 | Promotion to Lieutenant First Class | 80/80 |
| Zork I 119 | Inside the Barrow | 350/350 |
| Zork III 25 | Completed quest | 7/7 |
| Suspended 8 | Task complete | Rank 1 |

## Shared planning

Each game exposes operations with required resources, produced resources
and any resources they consume. `tools/task_plan.py` works backward from
the terminal operation. It follows unique producers directly when facts
persist. With competing producers or deletions it regresses the joint
requirements through the [room table](story-plan.md).

The executor offers only ready operations to the game. A job can complete,
start work or defer while its actor travels. Only completion releases its
consumers. Among independent jobs the default tie break is declaration order.
Suspended prioritizes the climate deadline and then the longest remaining
dependency chain.

The JSON field `dependencies` lists producer and consumer names with
the resources that constrain their order. `objectives` pairs each completed
operation with the number of accepted commands so far. Concurrent jobs
can span several such boundaries. A missing edge means the model declares
no direct constraint. It does not prove all orderings work in the VM.

Planetfall and both Zorks share directional command selection and shortest
paths in `tools/story_routes.py`. Both Zorks also share inventory planning.
The holder is the trophy case in Zork I and the player in Zork III. The
planner skips resources already present at boot, checks custody at each
declared use and verifies deliveries. Failed encounters restore a checkpoint
before advancing from a safe prompt. Intermediate requirements can name
a different holder, including a room where a tool must be staged.

## Recovering victory requirements

Each adapter knows a distinctive fragment of its winning text. The solver
matches that fragment against strings decoded from the current story.
For room handlers it intersects the matching instructions with the lifted
output sites and uses the owning object property to identify the room.
The local guards in the report are necessary tests. They can omit
alternatives that merge before the output.

* **Planetfall** uses the recovered promotion address for both the
  [repair analysis](planetfall.md#story-only-experiment) and the timer
  analysis. The solver checks the handler condition against the three
  repair flags and arrival event.
* **Zork I** follows the conditional exit into the ending room backward
  to its flag setter and score equality. It identifies the property passed
  to the score adder, the container whose contents contribute points and
  the property used to value deposits. The total must match the threshold.
  The resulting inventory goal includes 19 intact trophies. The four
  scoring rooms are reported separately. The final walk command must
  imply the output under the recovered event and parser bindings.
  For each initially hidden or absent trophy, `goal.operations` records
  the writer, guards and grammar binding. The solver follows enabled
  timer registrations back to their commands and recursively resolves
  missing global conditions with unique literal setters. For the trunk,
  this yields the button, bolt and wrench, and the drain timer. The VM
  checks the enable flag and the trunk's visibility. The excavation stops when the
  hidden bit clears, bounded by the counter equality. The conversion
  handler identifies the material, machine and tool.
* **Zork III** identifies a door transfer guarded by a call that checks
  the player's possessions. Z3 checks that the helper returns true exactly
  when all the inferred items are held. The planner obtains the door
  command from the grammar and the last move from the room graph.
  Equipment moves with identical guards identify the carrier, duel state
  and items recovered together. See `gate.transfer`.
* **Suspended** finds a counted table of distinct selectors sharing a
  handler. It traces the terminal call back to the flag writes, tests
  which entry values are necessary and schedules the resulting fuse and
  cable repairs. The power and vision handlers identify chip placements,
  the required optics, the technician and the tool condition. The planner
  compares those requirements with installed components to select parts.
  Satisfied chip, optics and cable requirements prune unnecessary pickups,
  tool installation, fuse isolation and cutter trips.
  The terminal routine is opaque to the symbolic compiler.
  The disassembler checks its output text and dfrotz verifies the result.

The release adapters still provide puzzle strategies, many object roles,
and knowledge of the relevant code patterns. Examples include the mine
basket, the Royal Puzzle, the robot repair jobs and the two-press reset.
The program does not identify a winning narrative in an unfamiliar story
without a supplied marker or invent new puzzle strategies.

The tests in `tools/test_specialized_win.py` run with a renamed story in an
otherwise empty working directory. They cover two seeds per release.
Other seeds can produce different fights, thefts and timing. The Rust
search policy is unchanged.

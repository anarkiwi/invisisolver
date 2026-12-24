# Win Planetfall, Zork I, Zork III and Suspended from the story

Build the [release interpreter](../README.md#build-and-run), install the
[Python dependencies](stoneburner.md) and install dfrotz 2.54 at
`/usr/games/dfrotz`. Supply a private copy of one of the releases below.
The filename is arbitrary. Run from the repository root.

```sh
umask 077
python -m tools.story_win target/planetfall.z3 >target/promotion.json
python -m tools.story_win target/zork1.z3 >target/barrow.json
python -m tools.story_win target/zork3.z3 >target/quest.json
python -m tools.story_win target/suspended.z3 >target/reset.json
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
before advancing from a safe prompt.

## Release-specific knowledge

The adapters supply objectives, action implementations and victory tests.
They still determine the puzzle boundaries and many prerequisites. Adding
a new story requires a new adapter.

* **Planetfall** uses the release 37 victory output address built into
  the adapter. The [Planetfall analysis](planetfall.md#story-only-experiment)
  recovers repair flags, access requirements, transport and survival rules.

* **Zork I** reads treasure values, excludes damaged variants and works
  backward from a complete trophy case. Its expeditions handle special
  movement, combat, excavation, river travel and the mine basket.
* **Zork III** reads the Royal Puzzle board from memory and searches
  wall pushes, grouping all reachable walking positions between pushes.
  Travel and door commands come from the story map. The planner observes
  the aqueduct, lake, duel and guard state and checks equipment before
  entering the final dungeon.
* **Suspended** schedules robot jobs by deadline and remaining dependency
  length. Other robots can work during travel. The live socket contents
  and terminal predicates determine the wire exchanges. Symbolic execution
  of the circle handler selects the reset buttons from the current game.

The tests in `tools/test_story_win.py` run with a renamed story in an
otherwise empty working directory. They cover two seeds per release.
Other seeds can produce different fights, thefts and timing. The Rust
search policy is unchanged.

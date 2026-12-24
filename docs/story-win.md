# Win Zork I, Zork III and Suspended from the story

Build the [release interpreter](../README.md#build-and-run), install the
[Python dependencies](stoneburner.md) and install dfrotz 2.54 at
`/usr/games/dfrotz`. Supply a private copy of one of the releases below.
The filename is arbitrary. Run from the repository root.

```sh
umask 077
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
| Zork I 119 | Inside the Barrow | 350/350 |
| Zork III 25 | Completed quest | 7/7 |
| Suspended 8 | Task complete | Rank 1 |

## What the planners compute

* **Zork I** reads treasure values, excludes damaged variants and works
  backward from a complete trophy case. The shared scheduler traces
  mandatory producers directly when each resource has one producer and
  no operation deletes a resource. The planner routes expeditions over
  the story map, checks inventory transfers, and revisits safe prompts
  after unsuccessful encounters. Only successful inputs reach the replay.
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

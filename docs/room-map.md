# Static room maps

The [extractor](../tools/room_map.py) takes a pinned V3 story and a release solver.
It reads the object directory, grammar, exit properties and lifted helper calls.
No commands or solution data enter extraction. Keep generated files private.

## Inspect one map

Use the [study environment](stoneburner.md) and Graphviz for SVG rendering.
Room IDs are local to a story release. The route example crosses the
Planetfall storage door.

```sh
umask 077
mkdir -p target/maps
python -m tools.room_map target/planetfall.z3 >target/maps/planetfall.json
python -m tools.room_map target/planetfall.z3 --dot >target/maps/planetfall.dot
sfdp -Gstart=42 -Goverlap=prism -Gsplines=line -Tsvg target/maps/planetfall.dot -o target/maps/planetfall.svg
python -m tools.room_map target/planetfall.z3 --route 217 187
```

The route is a shortest directed path by hop count. Each step lists alternative
edges and their conditions. It assumes every candidate edge is possible.
It does not simulate actions, inventory, tides or elapsed time.

| SVG color | Edge source |
| --- | --- |
| Gray | Direct property |
| Amber | Door or conditional property |
| Blue | Exit routine returning a room |
| Purple | Grammar handler calling a movement helper |
| Teal | Other room-specific callback |
| Red | Possible arrival redirect through an intermediate room |

Parallel edges of the same kind share a label and a guard tooltip. JSON
preserves individual alternatives. The room container is inferred from
the most common nonzero parent of objects with direction properties.
The graph includes its children even if they lack exits. Unresolved
properties include text responses and routines with no known room return.

Each edge identifies its source object, destination and available evidence.
Guard lists combine dominating branch tests. A field, operation, operands
and truth requirement describe an evaluable test. Unresolved tests retain
instruction references when available. Direction verbs bind the parser's
direct object to the direction code. Other parser inputs can change after
the prompt. A missing test does not establish unconditional access.

## Planning

The [acquisition compiler](puzzles.md#infer-acquisition-dependencies) splits
door crossings into intermediate graph nodes and computes immediate dominators
from the actor's initial room. A door dominating the target room becomes a
candidate prerequisite, even several steps upstream. A mapped bypass can
remove that prerequisite. Missing edges can create false requirements and
infeasible edges can hide real ones. The [live access policy](puzzles.md#live-room-routing) recomputes routes at each expansion. The compiler sends hints to the
experimental search. The VM still verifies each action.

## Measure coverage

The [audit](../tools/map_audit.py) writes each map before opening the matching
[guided fixture](guided.md). It uses the native replay checks, then compares
consecutive prompts. The four single-player games use the current room global.
Suspended uses the six robots' parent changes, including moves into a vehicle.
Multiple changes between prompts can appear as one transition.

```sh
python -m tools.map_audit target/maps/panel --seed 1 >target/maps/report.json
```

Seed 1 results use the pinned development releases. Pairs count distinct
ordered endpoints. Moves include repetitions. The guard column counts
successful moves with at least one passing guarded alternative among mapped
moves lacking a plain edge. A match establishes endpoint coverage only.
An alternative can use a different command from the walkthrough.

| Story | Static rooms | Visited locations mapped | Pairs covered | Moves covered | Guard agreement |
| --- | ---: | ---: | ---: | ---: | ---: |
| Planetfall | 105 | 65/65 | 100/100 | 153/153 | 35/37 |
| Suspended | 63 | 48/49 | 77/82 | 145/151 | 1/5 |
| Zork I | 110 | 86/86 | 140/142 | 240/243 | 42/44 |
| Zork II | 86 | 70/70 | 108/128 | 149/169 | 18/20 |
| Zork III | 89 | 55/55 | 67/81 | 113/127 | 20/23 |

The audit also forks at most one predicted blocked direction per
single-player prompt. The room changed on 0/110 probes for Planetfall,
3/57 for Zork I, 0/43 for Zork II and 8/117 for Zork III. A changed room
can reflect an event. Staying put alone does not prove the predicted cause.
Robot orders require a separate probe protocol.

Planetfall's booth transfer and arrival redirect have known destination
candidates but incomplete prompt-level guard agreement. Missing pairs
elsewhere include Suspended's vehicle, Zork I's mirror, Zork II's balloon
and timed returns in Zork III. Full map completeness remains unverified.

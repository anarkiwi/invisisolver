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

## Planetfall reachability and the ending

Run the static analysis on the pinned V3 release with one player and room
global 0. The optional output PC comes from the labelled puzzle fixture.

```sh
umask 077
mkdir -p target/maps
python -m tools.room_closure target/planetfall.z3 --terminal-pc 78302 > target/maps/closure.json
```

The extractor recognizes paired vocabulary and handler entries through the
IR copy into a callable property. This exposes the elevator control routine
41402 and its registered callback 77584. The selector (global 174) and
door (object 119, attribute 11) gate the exit from room 113 to room 190.

- `walking` closes only projected exits from the initial player location.
  It reaches four rooms. The pod exits require object 182's open bit.
- `waves` records changes to reachable rooms and blocked exits as finite
  rules add possible values. Wave numbers measure propagation, not turns.
  `sites` follows exact writers recursively. Indirect candidates remain
  separate. Values from incompatible histories can coexist.
- `terminal` identifies the handler owning the supplied output. Z3 checks
  equivalence at handler entry against its literal guards. The main loop
  dispatches event 6 at PC 23126 to the actor's parent after command
  processing. In room 190 the output requires that event and nonzero
  globals 55, 59 and 117. The proof covers the local handler only.
- Add `--commands PATH --seed 1` for a separate replay of one command per
  line after extraction. The winning guide visits 65 distinct rooms, all
  included among the 105 relaxed rooms. Coverage alone cannot establish
  that a single playable route satisfies the guards.

## Reconstruct one assisted history

Use the [Planetfall fixture](planetfall.md) and the study environment.
Extract a private interaction fixture separately from the map search.

```sh
umask 077
tests/planetfall-solve.sh 1
python -m tools.room_history target/interactions.json --extract target/planetfall-solve/seed-1.commands
python -m tools.room_history target/interactions.json >target/history.json
jq -r '.commands[]' target/history.json >target/history.commands
```

Extraction retains ordered interactions, their room IDs and selected field
changes from waits. The watched fields are hand selected for Planetfall.
It removes compass commands, intermediate rooms, wait counts and the ending
from the lift onward. Use the same seed throughout. Reconstruction routes
to each interaction by shortest path. It checks moves in a fresh replay
of the entire prefix, excludes failed edges for that leg and tries again.
It advances to the first matching event within a bounded wait probe.
A missed event, exhausted route or failed checkpoint ends the experiment.
The assisted symbolic lift model supplies the final commands. The native
replay checks room and repair predicates, and dfrotz checks promotion
and full score.

Seed 1 produced a 328-command win from 116 interactions and 15 event
targets. The three repairs held together by turn 260. The speck hit
opened the door on turn 297. Selecting the floor on turn 324 closed it
and the callback reopened it on turn 327. Treating door opening as
permanent would allow an impossible immediate exit. The interaction
locations, order and event targets still depend on the winning guide.

## Correlated puzzle states

Run `python -m tools.room_mutex` to enumerate two small projections from
the story without replay. Adding `--fixture target/interactions.json`
also schedules the late repairs and verifies a complete assisted history.

The repair projection reaches 180 of 288 combinations and the lift
projection reaches 16 of 48. Absent pairs and minimal triples are relative
to the finite compiler. It may omit writes or relax guards. Separately,
Z3 verifies that the two selector stores exclude immediate passage and
that the callback restores both entrance conditions. These checks assume
execution reaches those instructions.

All six repair orders survive projection. The scheduling experiment
retains communications first and supplies unordered course and defense
blocks by room. On seed 1 the shorter mapped route puts defense first.
The 325-command result earned the promotion and 80/80 in dfrotz.

## Room and inventory planning

Run the experimental planner from a boot prompt with a labelled ending
instruction and a room objective. The room overrides the terminal tests.
The example requests the far side of the Planetfall rift.

```sh
python -m tools.location_ir target/planetfall.z3 78302 --room 106 >target/rift.json
```

Each label pairs a room with simultaneous field requirements for the
remaining path. Moving backward across a pickup replaces possession with
the pickup conditions. A recognized instrument transfer can itself
require another carried object. The planner infers these links from
object handlers and grammar. It prefers recognized tool transfers over
generic pickups for the same gate key. This can exclude valid alternatives.

`carry_before` lists required direct possessions by step. `cost` counts
symbolic commands. During replay the planner can add drops before generic
pickups using a recognized recursive weight routine. It preserves live
parent requirements and prefers recently acquired items over starting
equipment at equal weight. Inspect `replay.commands` for the actual count.
A failed replay identifies a divergence and does not trigger replanning.

The relaxed frontier ignores correlations. A symbolic witness can omit
guards or side effects. Shared doors, nested contents, actor scope and
time-dependent callbacks require VM verification. A successful replay
checks the requested room and predicates only. This experiment does
not certify an ending or change the Rust search policy.

### Containment queries

Parent assignments represent moves. A vehicle move leaves its passengers'
direct parents unchanged. The planner resolves ancestry to the first room
and rejects assignments that would make an object its own ancestor.
The following goals use the same room query as above.

| Goal argument | Meaning |
|---|---|
| `--goal '{"parent:94":52}'` | The actor directly holds the magnet. |
| `--goal '{"within:94":52}'` | The actor holds the magnet directly or inside another object. |
| `--goal '{"access:94":52}'` | The actor holds the magnet and intervening containers satisfy known open tests. |
| `--goal '{"child:239":0}'` | No object is inside the microfilm reader. |

The compiler infers an access boundary when a transfer into an object
tests the open attribute identified by the grammar. Missing tests leave
access optimistic. Only zero versus nonzero child tests derive from
parent links. First-child identity and sibling order still require
ordered list semantics. A room goal must have a compiled exit or event
to reach it, even if the actor is riding in a vehicle.

### Scheduled exits

For each newly reached room with a relevant timer or blocked exit, the planner follows local producers
backward from exit guards. It looks for an object handler that registers a
known callback and enables the returned timer row. When that callback
writes a required field, the planner probes the handler's command followed
by waits in the native VM. It retains the command and observed delay as a
local transition with the handler's guards and the callback fields observed
changing at the crossing. The final route is replayed from boot. Delays can
vary with history and seed.

Use `--room 234` or `--room 93` to test calling and entering the upper or
lower elevator. Inspect `steps[].rule.callback` and `steps[].commands`.
Use `--room 168` or `--room 114` for the upper and lower rides. The planner
regresses the control's guards through local actions and carried items.
For binary actions with a known direct object and a unique handler owner,
the owner can supply the missing indirect object. Inspect
`frontier.probes` for the trigger, callback, prerequisite search status,
and replay mismatches.

### Reusing verified arrivals

Within a run, the planner records command prefixes and VM field changes
at verified arrivals. Backward search can join a suffix to a prefix in
the same room if that one history satisfies every live field constraint.
This permits reuse of a deployed ladder across queries with different
goals. A suffix requiring both a card and a deployed ladder needs one
history satisfying both. The cache does not merge inventory from different
histories.

`reused` counts commands in the selected prefix. The first reported step
then contains the cached commands and checkpoint room. `path` indexes
the remaining symbolic operations. The first compatible join can be
longer than the shortest plan. Replay still runs from boot because
unmodeled state and timer delays can invalidate a symbolic suffix.

A relaxed room can depend on incompatible histories. The status
`outside relaxed frontier` means the compiled graph lacks a route even
with correlations ignored.

### Stranded resources

Run the audit on a pinned V3 story. The static pass starts at the boot
prompt and needs no solution or terminal label. Keep reports private.

```sh
python -m tools.stranded target/planetfall.z3 >target/stranded.json
python -m tools.stranded target/planetfall.z3 --terminal-pc 78302 >target/with-events.json
```

The second command adds terminal guards, timer discovery and the probe
log. Use `--without-helpers` to compare against compilation without direct
helper composition. The compiler reuses guarded write prefixes from
literal zero-argument callees one level deep, carrying the caller's
parser bindings and discharging guards on known preceding writes.

`fixed` lists tested fields with a single value in the relaxed command
closure. A constant can be intentional. Each finding identifies an
unsatisfied test, its initial value, readers and compatible writers.
Start with `unbound helper` and inspect the call PCs under `origins`.
A `blocked command` has a binding but lacks a reachable producer for
the requested value. An `unprojected` write exists in raw IR only.
Dynamic selectors are listed as possible aliases. A missing direct
writer can indicate a static property or unresolved alias.

Timer roots come from registered callback tables. Supply repeated
`--actor OBJECT_ID` arguments for known actor handlers. Other property
handlers retain object provenance. Actor and timer provenance alone
does not establish that a routine will run. The audit tests individual
predicates and can miss contradictions across fields, incomplete IR,
and command failures. Use the VM replay to check a concrete route.

### Planetfall resource prototype

This assisted experiment replaces selected interactions in a seed-matched
[room history](#reconstruct-one-assisted-history). Prepare the story,
guide and dfrotz as in the [Planetfall fixture](planetfall.md). Keep the
commands and reports private.

```sh
umask 077
tests/planetfall-solve.sh 1
python -m tools.room_history target/interactions.json --extract target/planetfall-solve/seed-1.commands
python -m tools.planet_resources target/interactions.json --seed 1 >target/resources.json
```

The prototype retains the guide's pickup windows, ordering between
puzzles, communications inputs, inventory cleanup and most lab actions.
It uses hand-selected Planetfall field IDs and command bindings. The
location planner and incumbent solver remain unchanged.

- The shuttle planner reads the station distance and acceleration and
  braking steps from callback 35422. For acceleration A and braking B,
  a complete speed cycle needs B/gcd(A,B) accelerating ticks and
  A/gcd(A,B) braking ticks. It uses the largest whole number of cycles
  that fit, coasts for the remainder and checks the station change and
  zero velocity together in replay.
- Repair goals require the corresponding inventory in the same history.
  The defense goal adds a trip to the repair room, checks Floyd's presence
  before each order and requires the board in the player's possession
  before installation. The computer room light is checked on arrival.
- The laser fires until the door opens. The existing symbolic lift planner
  schedules the selector and arrival callback. Inspect
  `changes["attribute:119:11"]` for opening, closure and reopening.

The native replay checks the three repairs together at the terminal room.
Independent dfrotz replay checks promotion and full score. A failed
prerequisite or missed event stops reconstruction. The prototype does
not search for alternative pickup windows or recover dropped items.

### Joint dependency recovery

Run the static analysis with the pinned Planetfall story and a terminal
output PC. The optional second run uses the private seed-matched interaction
fixture described above. Keep both reports private.

```sh
umask 077
python -m tools.joint_replay 78302 >target/joint.json
python -m tools.joint_replay 78302 --fixture target/interactions.json >target/joint-win.json
```

The analysis runs before fixture loading. It recovers the terminal room
and guards, groups grounded producers by work site and follows guard
dependencies through compatible writes. The report separates several
kinds of evidence.

- `cuts` groups exits by callbacks that can write their unmet guards.
  Removing all such edges for a callback identifies disconnected goal
  sites. A cut can have alternative crossings or other writers. Motion
  recovery recognizes opposite velocity updates and a unit position
  counter. The control must be accessible on the departure side.
- `repairs` and `pickups` record operation alternatives. The analysis
  adds custody for direct operands consumed by binary actions and joins
  actor transfers to co-located preparatory actions. Instrument-assisted
  extraction uses the object's room and resolves names against inventory.
- `remote` follows a literal call from a carried tool to a helper that
  changes an entrance condition. `entrances` conjoins the remaining
  repairs with the final movement guards. A selector can destroy a
  condition that its registered callback subsequently restores.
- `pools` collects consumables sharing a guarded removal and reset.
  Planetfall's goo handler removes one operand, resets hunger and
  schedules the same callback before selecting the color-specific text.
  The native test replays every ordered pair of distinct portions.
  Equivalence applies to this resource effect. Each choice leaves
  different object identities in the kit.
- `count_limit` identifies the global compared to the number of direct
  inventory children before a random drop check. Pickup planning prefers
  a load-exempt carried container when the object fits its remaining
  capacity. It does not predict the random draw.

The assisted replay retains interaction windows, meal timing, communications
inputs, gear collection, cleanup, the lab checkpoint and several other
puzzles. The fixture adapter removes selected commands and color choices.
Local regression preserves live repair flags and replans on observed
prompts. The VM checks the resulting history and dfrotz independently
checks the ending and score. Projected rules may omit guards and effects.
The static report alone establishes neither reachability nor a whole-game
plan. The experiment does not change the incumbent solver.

## Recursive Planetfall study

Run `python -m tools.recursive_search 78302` with the same private story
and release solver as the joint study. Keep the JSON output private.
The positional argument identifies the victory output instruction.
`--limit` bounds joint regression. Add `--fixture PATH` to evaluate a
private JSON array from `room_history.extract(turns, 113)` after search.

Each condition in `dependencies` has alternative producer actions.
Each action requires all its guards at the same prompt. Movement uses
a separate room field. The roots distinguish victory, resource resets
and alternatives for escaping individual potential losses. A failure
branch may never execute. Forward support pools values across histories,
so supported conditions can conflict. Unsupported cycles and unbound
leaves can belong to optional alternatives.

`search` attempts the terminal conjunction on the location table.
The hazard and dose projections are diagnostic. Search does not yet
schedule their recurring demands. `assisted` measures a separate
reconstruction. Its Planetfall fixture mask supplies task types, visits,
ride boundaries, delivery count and remaining interactions. The planner
uses live containment for carried tools, checks requested fluid against
the selected dose and verifies each decrement. The VM and dfrotz check
the combined history. Counts describe retained inputs and task windows,
not the number of commands executed.

The assisted replay discards meal tasks before planning. When an observed
counter branch jumps directly to a known loss call in its callback,
the planner rejects the prefix. For a counter with a consumable reset,
it locates the first interaction boundary in the latest uninterrupted
interval where the reset guards, container access and available stock
coincide. It inserts the reset and reconstructs the history from boot.
`replay.safety` records the failed turn and insertion boundary for each
repair. The method requires a suitable interaction boundary and can miss
indirect loss paths. It does not establish that the chosen reset timing
is unique or optimal.

## Learning an order from a winning game

Run the first command with the private Planetfall guide. The second
loads the saved graph and the story. Keep both outputs private.

```sh
umask 077
mkdir -p target/locations
python -m tools.solution_graph 78302 --seed 1 >target/locations/graph-1.json
python -m tools.solution_graph 78302 --graph target/locations/graph-1.json --seed 2 >target/locations/graph-win-2.json
```

A vertex groups a command and its following waits. Its ID is the first
turn in the demonstration. The VM supplies reads before writes and net
prompt changes. Object transfers also require the observed previous
parent. Global changes are tracked when they cross a lifted comparison,
with exact tracking for location and the coolant cycle. Values recorded
in `needs` are observations. Different counter values can satisfy the
same tests.

- `edges` records the latest writer supplying each read (`supports`),
  reads that precede a competing write (`protects`) and successive
  writes (`overwrites`). `covers` removes transitive edges for display.
- `custody` indexes transfers by object parent field. Each entry names
  the writer, resulting parent and subsequent readers of that version.
- `reversed` lists the pairs that changed order in a second verified
  win on the training seed. The scheduler prefers later demonstrated
  actions among those with no remaining prerequisites.
- The transfer run reconstructs movement, event delays, meals and
  selected interactions from the scheduled requests. It observes the
  new delivery count and repeats the demonstrated round trip before
  the last joint release of its carried inputs. The prototype requires
  two observed deliveries and supports equal or larger counts.

These links preserve one observed way of satisfying the game. VM reads
include incidental inventory scans, and location changes preserve most
of the route. An edge alone does not establish universal necessity.
Omitted parser state and indirect effects can also invalidate a proposed
order. The training order, its alternative and the reconstructed game
each require joint goal and independent ending checks.

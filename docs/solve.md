# Full-game planning

`--solve` starts a story from its initial VM state, generates commands and checks the resulting inputs in another fresh VM. It uses [ZIL IR](zil.md), a [victory oracle](oracle.md) and a hand-authored [domain](../tests/domains). The domain supplies puzzle knowledge, including staging decisions, places to perform actions, and some action bindings and parser phrases. The solver runs without a Rhai script, a command transcript or a saved game. It needs a domain for each release.

## Zork I

[Build the binary and fixtures](../README.md#build) and install the matching [MLIR plugin](zil.md#experimental-planner). The recovery example uses the dezorkify dependency pinned in Cargo.lock. Set `Z_PLUGIN` to the plugin library. Keep stories, recovered IR, traces and generated plans in private storage.

```sh
umask 077
cargo build --release --locked --example recover
target/release/examples/recover target/zork1.z3 >target/zork1.json
solver=target/release/invisisolver
"$solver" target/zork1.z3 --solve target/zork1.json tests/oracles/zork1.json \
    tests/domains/zork1.json 600 1 10000 >target/solution.json
jq '{passed,executed,inputs:(.inputs|length),blocked}' target/solution.json
jq '{seed,inputs}' target/solution.json |
    "$solver" target/zork1.z3 --oracle tests/oracles/zork1.json -
```

The final arguments bound committed inputs, select the random seed and bound total VM command probes. Probes include navigation search, failed refinements, retries and committed inputs. Restoring a checkpoint refunds no probes. The independent replay has its own VM and consumes only the generated `inputs`. Check `passed`, the replay `verdict` and the process exit status. On a planning failure, `blocked` describes the failed objective and the inputs may be incomplete. Set `INVISISOLVER_TRACE=1` for decisions or `INVISISOLVER_DELTAS=1` for JSON state changes on standard error.

## Domain

The [Zork I domain](../tests/domains/zork1.json) groups objectives into expeditions. For example, the dam and reservoir govern access to a submerged treasure. Opening the dam belongs to a separate expedition. The oracle dependency schedules it before retrieval. The player may do other work while water drains.

* `player` and `home` use object names or `#ID`. `actions` supplies parser action numbers and the open and lit attribute numbers from the pinned release. `equipment` is retained at home. `maintain` lists properties to reestablish there. `light` identifies a lamp and an alternative source. The solver also looks for timer registrations suspended by extinguishing an object and verifies suspension against the live countdown.
* `trips` names sets of `goals`. The planner expands mandatory oracle ancestors and topologically orders the resulting dependencies and explicit trip `after` constraints. Strategy preferences and goal order break ties. A domain chooses a branch for alternative objectives, such as the yellow case in Moonmist. The complete oracle judges all requirements, including live deposits, response windows and forbidden states.
* A trip returns home and unloads spare objects unless marked `stay`, `finish` or `concurrent`. A `finish` trip follows every other trip. A `stochastic` trip can restart from its checkpoint after a legal diversion consumes randomness. The seed and the VM's random state are never edited.
* `methods` maps oracle milestone IDs, state predicates or local names to methods. A local name declares its target with `reach`. The special goal `win` uses the oracle ending. `needs` recursively establishes prerequisites in the listed order, skipping satisfied objectives. `at` and `follow` request routes to rooms and moving actors. `unload` frees inventory at a site.
* The planner can retrieve and place items, open containers, change lighting and regress facts through recovered effects. `via` constrains action selection. `binding` supplies an IR action number and arguments. A `global:N` argument resolves the current object number at slot N. The grammar generates variants from aliases, prepositions, nouns and adjectives. `intent` supplies one parser input, and `match_global` selects one from a zero-based table. `questions` maps prompt PCs in hexadecimal to replies.
* `mode` defaults to a single verified operation. `combat` can reacquire a `weapon` and try again after a random outcome. `repeat` requires a change to the `advance` global or completion. `wait` and `drift` use the wait and observation actions or a supplied intent until the goal holds. `terminal` finds actions leading to a victory PC in a room handler, including entry into an adjacent room.
* A `concurrent` trip builds a dependency graph of orders and prioritizes ready jobs by their number of distinct dependents. `actor` addresses an order to the named object. `dispatch` allows other orders after movement begins. Dependents wait for the actual arrival predicate. [Suspended](../tests/domains/suspended.json) uses this for six robots and reads the two randomized keys from live globals.

Navigation searches VM snapshots breadth first, with IR exits and a fallback for a closed door. It rejects observed deaths and forbidden states. The key is the room plus an optional `location_global`. `avoid` excludes intermediate rooms. The key can merge routes with different inventory, clock or actor state. Search is bounded and incomplete. It does not exhaustively reorder independent trips or infer a new game's puzzle methods from IR alone.

## Verify the catalog subset

The checked-in domains cover Deadline, Mini-Zork I, Moonmist (yellow), Plundered Hearts, Suspect, Suspended, Wishbringer, The Witness and Zork I. Use the releases named by the oracles. Suspended here uses the catalog release, which differs from the short search fixture.

After installing the [fixture dependencies](../README.md#verify), prepare private inputs and run the separate replay checks. The script accepts one or more seeds and defaults to seeds 1 through 10. Each row gives the game, seed, inputs, probes, milestones attained and replay status.

```sh
set -eu
umask 077
fixturecache fetch tests/infocom.toml
mkdir -p target/stories target/ir
for domain in tests/domains/*.json; do
    name=$(basename "$domain" .json)
    story=target/zork1.z3
    if [ "$name" != zork1 ]; then
        story=$(fixturecache path tests/infocom.toml "$name")
    fi
    cp "$story" "target/stories/$name"
    target/release/examples/recover "$story" >"target/ir/$name.json"
done
tests/solve.sh target/stories target/ir target/wins
```
